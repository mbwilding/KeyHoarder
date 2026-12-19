# SPI rearming on stock and Embassy

## Embassy executor wake delivery

The [executor replay](../keyboards/dygma/defy/neuron-wireless/examples/rearm/executor.rs) uses an Embassy task on its Cortex M thread executor. It drains the initial event with SEV and WFE. The first read either precedes the next WFE or comes from a one shot SysTick with reload 512. The other socket interrupts while that task is running, after the bridge sees no pending completion and before USB. Each group covers both socket orders and both initial wake timings.

| Cases | Socket waker | Worst first wait | Worst second wait | Latest USB start | Longest span |
| --- | --- | ---: | ---: | ---: | ---: |
| 442 to 445 | Direct task waker | 1,056 | 4,826 | 2,528 | 8,203 |
| 446 to 449 | Record and forward | 1,101 | 4,871 | 2,603 | 8,293 |
| 450 to 453 | Record, forward and poll again before USB | 1,101 | 1,029 | 4,437 | 8,943 |

The [counter](../tools/qemu-trace/src/bin/rearm-count.rs) measures QEMU guest instructions from each interrupt entry to its release store. USB start and total span are relative to the first interrupt entry. They exclude time asleep. The [recording waker](../keyboards/dygma/defy/neuron-wireless/examples/rearm/profile.rs) forwards through Embassy's AtomicWaker. Each case advanced a mocked Focus colour table read by 64 bytes.

All 12 cases repeated identically. Each scheduled the task once for setup and twice for incoming reads. No wait returned without a task poll. A final executor poll found no further queued task. Immediate service moved the second release ahead of USB, delaying USB by 1,834 instructions compared with forwarding alone. The second interrupt had already queued another task poll, which now found no socket completion. The longer overall span and redundant poll are reasons to keep this experimental.

Run `cargo xtask rearm --trace-expiry --trace-stack`. This isolates socket scheduling with a manually polled USB mock and no housekeeping timer. It does not establish physical sleep, power use or live USB behaviour.

## Interrupts during the completion scan

The [replay](../keyboards/dygma/defy/neuron-wireless/examples/rearm/retry.rs) injects the second read before each of the eight Embassy signal checks and immediately after the last check. Each boundary runs with both socket orders and both replacement write states. The first socket has already rearmed. The [probe](../keyboards/dygma/defy/neuron-wireless/examples/rearm.rs) checks four completion signals per socket, left first. These reads use the first signal of each socket. An arrival after its signal has been checked can therefore leave work pending even when the scan returns false.

Cases 362 to 397 rely on the scan alone. Cases 398 to 433 check the [socket wake flag](../keyboards/dygma/defy/neuron-wireless/examples/rearm/profile.rs) once if the scan finds nothing. Both clear the earlier wake before scanning, leave completion signals intact and allow at most one extra bridge poll before USB. All 36 pairs inject at matching offsets.

| Policy | Reads serviced before USB | Worst late wait | Mean service span | Maximum service span |
| --- | ---: | ---: | ---: | ---: |
| Scan only | 12 of 36 | 4,860 | 2,984.5 | 4,210 |
| Scan plus wake check | 36 of 36 | 1,084 | 4,246.2 | 4,272 |

Waits and spans count QEMU guest instructions. The service span includes the injection hook. The fallback added 1,892 instructions before USB when it caught a missed read and one instruction when the scan already found the completion. The overall peak across measured turns remained 11,266 instructions. Each synthetic boundary has equal weight here. These counts do not estimate real arrival frequencies.

Cases 434 to 441 inject after the last wake check or during USB. All eight left the wake flag set and a completion pending until the normal post USB poll. Late waits peaked at 4,740 and 3,144 instructions respectively. The checks establish wake delivery in this replay. They do not cover an executor going to sleep or arrivals inside a critical section.

All 80 cases delivered 38 keyboard reports in order, completed two colour table reads and advanced Focus by 64 bytes per measured turn. The first original chord release remained at 12 simulated ms pending or 11 ms accepted. Events occupied 22,816 bytes. Painted traffic stack reached 8,572 bytes. The fallback remains experimental.

Both runs matched on all 80 commit windows and guest checks. Cases 363, 369, 375, 424, 428 and 433 varied by one instruction on the first left poll before commit. The overall peak was unchanged.

Run `cargo xtask rearm --trace-expiry --trace-stack`. Pair each case from 362 to 397 with its case number plus 36. Compare `offset`, `serviced`, `span` and `wait`.

## Conditional SPI polling on recovery commit

At `3d6f9e4`, the [replay](../keyboards/dygma/defy/neuron-wireless/examples/rearm.rs) checks the existing Embassy completion signals on both sockets with `Signal::signaled()`. This leaves each completion queued for its waiter. A pending signal triggers at most one more bridge poll before USB. The bridge still runs after USB. Production scheduling is unchanged.

The [comparison](../keyboards/dygma/defy/neuron-wireless/examples/rearm/retry.rs) uses the same recording waker for all three policies. Each group covers five matched arrival offsets, both socket orders and both replacement write states. The offsets were 1,449, 1,874, 1,901, 1,939 and 1,987 guest instructions from the service marker in this build.

| Policy | Cases | Second polls | Reads delayed through USB | Worst late read wait | Mean service span | Maximum service span |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Single | 294 to 313 | 0 | 8 | 4,743 | 2,772.5 | 3,466 |
| Always repeat | 314 to 333 | 20 | 0 | 1,035 | 4,117.8 | 4,124 |
| Conditional | 334 to 353 | 8 | 0 | 1,119 | 3,617.6 | 4,199 |

Waits and service spans count QEMU guest instructions. The span measures the work between the two markers before USB. Checking all eight signals added 121 instructions to a single poll when no work remained. Conditional polling saved 500.2 instructions on average against always polling twice, but increased the worst late read wait by 84. The overall measured peak stayed at 11,268 for all policies. These averages weight each synthetic case equally.

Cases 354 to 361 clear the [recording waker](../keyboards/dygma/defy/neuron-wireless/examples/rearm/profile.rs) after a negative check. They inject a read immediately afterwards or during USB. All eight observed a wake and a pending completion before the regular post USB poll, then an empty signal queue. Late reads waited up to 4,734 or 3,137 instructions respectively. This checks wake delivery in the replay. It does not exercise a sleeping executor or every interrupt point inside the signal scan.

Each case delivered 38 keyboard reports in order and completed two colour table reads. First chord release remained at 12 simulated ms pending or 11 ms accepted. Events occupied 22,816 bytes and painted traffic stack reached 8,556 bytes. The 28 new traces repeated with identical commit waits and peaks. Case 349 varied by one instruction on the first left poll. Three isolated repeats matched its second run.

Run `cargo xtask rearm --trace-expiry --trace-stack`. Compare `repolled`, `serviced`, `span` and `wait` across matching cases.

## Arrivals during SPI service

Cases 294 to 313 inject the second read while the bridge services the first, after the first socket has rearmed. Cases 314 to 333 repeat the same arrivals with one additional bridge poll before USB. Both policies still poll after USB. The workload retains the overlapping hold, fresh tap, Focus traffic and both replacement write states from the [staggered replay](#staggered-arrivals-around-spi-service-on-commit).

The table shows **one poll / two polls** in QEMU guest instructions from the late interrupt entry to that socket's release store. Offsets start at the service marker. A late left read means the right socket arrived first. Each row covers both socket orders and both write states.

| SysTick reload | Entry offset | Late left wait | Late right wait | Reads carried through USB with one poll |
| ---: | ---: | ---: | ---: | --- |
| 260 | 1,451 | 824 / 824 | 910 / 910 | Neither |
| 345 | 1,876 | 808 / 808 | 894 / 894 | Neither |
| 350 | 1,901 | 4,723 / 1,026 | 869 / 869 | Left |
| 358 | 1,941 | 4,683 / 986 | 829 / 829 | Left |
| 366 | 1,985 | 4,639 / 942 | 4,725 / 1,028 | Both |

The bridge polls left before right. At offsets 1,901 and 1,941 only a late right read still caught the final check. These samples bracket the transition for this build. They do not establish an exact hardware deadline.

The second poll recovered all eight missed reads across the 20 matched pairs. The interval between service markers before USB grew by 1,885 instructions when it caught a missed read and by 650 or 1,150 when both sockets were already armed. First arrivals waited 8,054 instructions on the left and 8,140 on the right with either policy. The overall peak across measured turns stayed at 11,251. Keep the unconditional second poll in the replay only.

Each case checked all 38 keyboard reports and completed two colour table reads. The first original chord release took 12 simulated ms pending or 11 ms accepted. Focus advanced 64 bytes per measured turn. Events occupied 22,816 bytes and painted traffic stack reached 8,532 bytes.

Run `cargo xtask rearm --trace-expiry --trace-stack`. The [counter](../tools/qemu-trace/src/bin/rearm-count.rs) checks interrupt and release order and whether the late socket rearmed before USB. If code generation shifts the window, recalibrate the [timer reloads](../keyboards/dygma/defy/neuron-wireless/examples/rearm/retry.rs) against the observed offsets.

## Staggered arrivals around SPI service on commit

Cases 274 to 293 repeat the [interrupted scan](#restarting-an-interrupted-recovery-scan) with an overlapping hold, a fresh tap, both socket orders and either a pending or accepted replacement write. One socket requests a read before the queue commits. The other arrives at a service boundary or during the USB poll. Every case still services both sockets after USB.

The table shows **first arrival / later arrival** in guest instructions on the commit turn. The [trace counter](../tools/qemu-trace/src/bin/rearm-count.rs) measures each socket from its own interrupt entry to its release store. When both reads wait together, the bridge handles the left socket first. When only the right socket is ready at early service, it releases first. The pending and accepted cases gave the same commit waits.

| Cases | Later arrival | Extra service | Left first | Right first |
| --- | --- | --- | ---: | ---: |
| 274 to 277 | Before USB | No | 11,936 / 5,381 | 12,757 / 4,560 |
| 278 to 281 | Just before service | Yes | 8,273 / 1,718 | 9,094 / 897 |
| 282 to 285 | Just after service | Yes | 8,015 / 4,624 | 8,101 / 4,538 |
| 286 to 289 | During USB | No | 11,981 / 3,764 | 12,802 / 2,943 |
| 290 to 293 | During USB | Yes | 8,015 / 3,029 | 8,101 / 2,943 |

The worst commit wait fell from 12,802 to 9,094 instructions. Across all measured turns the peak fell to 11,251 instructions. A request arriving just after service still waited up to 4,624 instructions. The extra poll changes when work runs, so these results establish neither total CPU savings nor physical timing margins.

The [guest](../keyboards/dygma/defy/neuron-wireless/examples/rearm/retry.rs) injects boundary reads directly and uses a one shot SysTick with reload 320 for arrivals during USB. It checks socket state before and after the USB poll. All cases delivered 38 keyboard reports in order and completed two colour table reads. Focus advanced 64 bytes per measured turn. The first original chord release remained at 12 simulated ms pending or 11 ms accepted. Events occupied 22,816 bytes and painted traffic stack reached 8,516 bytes.

All 20 cases reproduced the same commit waits and peaks. Case 286 varied by one instruction on the fifteenth measured poll before commit. Three isolated repeats matched its first run.

Run `cargo xtask rearm --trace-expiry --trace-stack` in the cached development shell. The `split` lines report zero based socket indices and waits in left then right order. Cases 56 to 153 retain their three percentage point arrival tolerance. Their [timer calibration](../keyboards/dygma/defy/neuron-wireless/examples/rearm/chord.rs) uses simultaneous commit spans measured in this build.

## Restarting an interrupted recovery scan

Keep the original input capture open while restarting the scan. Dropping it and starting a new capture moves the cutoff past any taps that arrived during the first attempt. The [host comparison](../keyboards/dygma/defy/neuron-wireless/src/tracked.rs) cancelled a partially scanned future, repeated the suppressed key and supplied a second tap across the restart. Recapture lost the first tap in both write states. Retaining the capture delivered both taps in order and cleared the suppression filter on commit.

The [QEMU replay](../keyboards/dygma/defy/neuron-wireless/examples/rearm/retry.rs) compares a fresh tap, an overlapping hold and a repeated key with both sockets reading during Focus transfers. It interrupts the second attempt and either drains or retries once. When USB blocks the projected release, the replay gives the writer one turn to complete before starting the new scan. The scan processes up to 171 entries per turn and stages eight release groups at a time.

| Policy | Cases | First chord release pending / accepted (ms) | Peak SPI wait pending / accepted (instructions) |
| --- | --- | ---: | ---: |
| Drain | 256 to 259, 266 to 267 | 161 / 160 | 10,979 / 11,224 |
| Restart | 260 to 265 | 12 / 11 | 12,601 / 12,601 |
| Restart and service SPI on commit before USB | 268 to 273 | 12 / 11 | 10,987 / 11,232 |

Each pair starts with the pending write. Times start at simulated USB resumption. Peaks cover the measured turns through the second socket's release store. Servicing SPI on commit reduced that turn's wait from 12,601 to 8,968 guest instructions in the pending overlap case. It moves work after the store. The measurements do not establish total CPU savings or the wait for a socket arriving just after service.

The stale hold lasted two simulated milliseconds pending and one when accepted. The replay verified 36 or 38 keyboard reports on restart and 194 or 196 on drain. Every timed turn advanced Focus by 64 bytes. Events occupied 22,816 bytes and painted traffic stack peaked at 8,508 bytes in these cases. Run the commands in the [cancellation replay](#cancelling-an-early-release). Production builds still retain the backlog.

## Cancelling an early release

At `d7f374b`, the experimental writer remembers which presses it removed from a replacement report. If capture ends, the writer filters those same keys out of subsequent keyboard snapshots until each disappears. A later press then passes through. The final old snapshot restores any continuous hold before fresh input. A mixed report with no later old snapshot now defers. USB acceptance still advances the tracker only after a successful write. Reset and successful queue replacement clear the filter.

Cases 256 to 259 cancel recovery after the second write starts. They use 171 entry scans, 511 logged releases, a 32 key chord, consecutive presses, a fresh tap and an optional overlapping hold. Both sockets receive simultaneous reads during Focus transfers. Each detailed trace matched on repeat.

| Cancellation | First stale hold | First original chord release after resume | Peak left wait | Peak right wait |
| --- | ---: | ---: | ---: | ---: |
| Pending across a second USB stall | 2 ms | 161 ms | 10,150 | 10,971 |
| Already accepted | 1 ms | 160 ms | 10,395 | 11,216 |

Times are simulated. Waits count QEMU guest instructions during recovery and the first few fallback writes. Each case checked all 194 or 196 keyboard reports, completed four Focus reads and ended with no held keys or logged releases. The second stale group stayed hidden, but cancellation still drained later unrelated taps. Events grew by 36 bytes to 22,816 bytes. Painted traffic stack reached 8,484 bytes in this build.

Host tests also cover mixed reports, modifier continuity, release log saturation after projection, fresh capture overflow, sequence wrap, reset and repeated presses. Run `cargo test --offline --locked -p dygma-neuron-wireless --features hid-tracking --lib --tests` and `cargo xtask rearm --trace-expiry --trace-stack`. Production firmware retains the original backlog policy.

## Early release of accepted stale keys

At `9a88b8f`, `HidResume::EarlyRelease` shortened the first stale hold from **11 or 12 simulated ms to 1 ms** when the next report added a press. The first stale group still reached USB. All successful recoveries suppressed the second group, preserved the original chord's release order and delivered the fresh tap. This remains an offline experiment.

The [tracker](../keyboards/dygma/defy/neuron-wireless/src/tracked.rs) compares the candidate second write with the accepted keyboard bitmap. If the candidate mixes releases with new presses, the [writer](../keyboards/dygma/defy/neuron-wireless/src/lib.rs) sends their intersection, which contains only the keys held across both reports. If the candidate only adds presses, the tracker looks for the first release group in the immediately following keyboard snapshot. The evidence must come from before capture and fit within 32 release bits. Without a complete qualifying group, the writer keeps the existing pause. Only a successful USB write advances the accepted state.

### Comparison with ReleaseOnly

Cases 232 to 255 replay the same 32 key chord, 511 release entries, fresh tap and optional overlapping left hold with both SPI sockets and Focus traffic. Each pair compares ReleaseOnly with EarlyRelease. The first stale press adds six letters in the release and consecutive cases. In the mixed cases it adds three letters, then the half replaces all three in a single scan. Every measured turn includes two simultaneous foreground SPI reads and a 64 byte Focus packet.

| Scan budget | Next report | Stale hold before | Stale hold after | First chord release before | First chord release after | SPI peak before | SPI peak after |
| ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 256 | Release | 1 ms | 1 ms | 10 ms | 10 ms | 13,312 | 13,312 |
| 256 | Additional press | 11 ms | 1 ms | 12 ms | 10 ms | 13,312 | 13,312 |
| 256 | Mixed | 11 ms | 1 ms | 12 ms | 10 ms | 13,312 | 13,312 |
| 171 | Release | 1 ms | 1 ms | 11 ms | 11 ms | 12,376 | 12,376 |
| 171 | Additional press | 12 ms | 1 ms | 13 ms | 11 ms | 12,467 | 12,376 |
| 171 | Mixed | 12 ms | 1 ms | 13 ms | 11 ms | 12,386 | 12,376 |

Times start at simulated USB resumption. SPI peaks count guest instructions through the second socket's release store across both fresh input patterns. EarlyRelease increased the second write turn from 7,221 to 9,193 instructions for consecutive presses. That turn stayed below the overall peak. The guest verified all 36 or 38 keyboard snapshots and completed each Focus read with 3,565 bytes over 56 packets. Events remained at 22,780 bytes and painted traffic stack reached 8,460 bytes.

All 24 new cases repeated identically. Across 212 detailed traces, only case 191 differed. Its sixth poll took one extra guest instruction on the second run for both sockets. Peaks stayed at 11,501 and 12,322 instructions. Three isolated repeats matched the first run. The keyboard reports and stack measurements agreed throughout.

At this revision, cancelling a pending replacement could expose a previously suppressed press. The [cancellation replay](#cancelling-an-early-release) covers the subsequent fix.

Run `cargo xtask rearm --trace-expiry --trace-stack` and `cargo test --offline --locked -p dygma-neuron-wireless --features hid-tracking --lib --tests`. Compare `held`, `after` and `peak` for each policy. These measurements do not establish physical SPI margins or USB latency.

## Servicing SPI before HID resumes

At `3304d95`, the best experimental result for limiting stale input and peak SPI delay was **171 entries per scan with a release check on the second write**. It reduced the largest wait from 14,402 to 12,467 guest instructions and prevented the second stale press. The first stale group could still stay down for 12 simulated ms. Keep production retention unchanged.

Cases 208 to 231 compare three policies on the same binary. All start with a pending write containing six stale letters on top of a 32 key chord. The next snapshot either releases those letters or adds six more from the other half. Both backlogs contain the same 511 release entries. Each comparison includes a fresh tap alone and a tap overlapping a left hold. The table gives the maximum SPI wait across these inputs, including the first USB turn after commit. Times are measured from USB resumption to the first release of the original chord.

| Entries | Policy | Peak instructions | Release next | Press next | Stale groups sent when a press follows |
| ---: | --- | ---: | ---: | ---: | ---: |
| 256 | Immediate | 14,402 | 9 ms | 12 ms | 2 |
| 256 | AfterService | 13,315 | 10 ms | 13 ms | 2 |
| 256 | ReleaseOnly | 13,315 | 10 ms | 12 ms | 1 |
| 171 | Immediate | 14,402 | 10 ms | 13 ms | 2 |
| 171 | AfterService | 12,593 | 11 ms | 14 ms | 2 |
| 171 | ReleaseOnly | 12,467 | 11 ms | 13 ms | 1 |

The [replay](../keyboards/dygma/defy/neuron-wireless/examples/rearm/retry.rs) advances one simulated millisecond per turn. Each timed turn issues simultaneous foreground reads on both sockets, advances a Focus read by 64 bytes and services both sockets. With immediate resumption, commit and the next HID write share a turn. The other two policies keep the [capture guard](../keyboards/dygma/defy/neuron-wireless/src/tracked.rs) through SPI service and drop it before the next USB turn. That turn peaked at 7,375 instructions. The 256 entry scan then became the slowest part of the deferred cases at that budget.

The [writer](../keyboards/dygma/defy/neuron-wireless/src/lib.rs) in ReleaseOnly accepts a second keyboard bitmap only if it removes at least one bit and adds none. Otherwise it waits with the report pending. Cancellation before commit leaves the original write available. Commit invalidates it and installs the reconstructed reports. Reset clears the queue and ends the pause. The guard has no independent timeout, so callers must drop it on every exit.

With a release next, the host saw the first stale group for 1 ms in all cases. With a second press next, immediate resumption held the first group for 10 or 11 ms at 256 or 171 entries respectively. Both deferred policies added 1 ms. ReleaseOnly skipped the second press and its matching release, saving one turn before the first original release compared with AfterService. All fresh transitions and original releases arrived in order. Each Focus read finished with 3,565 bytes over 56 packets. Events occupied 22,780 bytes and painted traffic stack reached 8,428 bytes.

Run `cargo xtask rearm --trace-expiry --trace-stack` and `cargo test --offline --locked -p dygma-neuron-wireless --features hid-tracking --lib --tests`. The last two pairs in `waits` cover commit and the next turn. The guest timestamps the first stale release at acceptance in `held` and reports original chord release latency in `after`. These are simulated measurements with no physical timing guarantee.

## Restarting after USB accepts a pending report

At `1487602`, restarting from the keyboard state accepted by the mock USB writer shortened the wait for the first original chord release from **160 simulated ms to between 9 and 12 ms** after USB resumed. The host still received one stale group of six keys pressed and released together. The other 158 stale snapshots were discarded. Production and optional reboot images still retain the queue.

The [experimental tracker](../keyboards/dygma/defy/neuron-wireless/src/tracked.rs) follows a limited number of successful keyboard writes from the backlog that existed when capture started. Each acceptance invalidates the current scan, updates the accepted bitmap and subtracts any acknowledged releases from the old log boundary. Fresh transitions stay in capture. Once the allowance runs out, the [USB task](../keyboards/dygma/defy/neuron-wireless/src/lib.rs) waits asynchronously before taking another HID report. Focus continues. Commit, reset or dropping the capture guard wakes the writer. Keep the guard scoped to bounded attempts and drop it on failure. There is no independent timeout on the pause.

### Results with 32 accepted keys

The [guest](../keyboards/dygma/defy/neuron-wireless/examples/rearm/retry.rs) starts with 511 release entries. A fresh tap fills the last slot during reconstruction. USB resumes on the retry and accepts one or two old snapshots. The guest then restarts from that accepted state. Each measured turn advances simulated time by 1 ms, processes a Focus packet and services simultaneous foreground reads on both SPI sockets. The table shows the first original release relative to USB resumption and the largest second socket wait in guest instructions. Retention controls use the fresh tap scenario.

| Cases | Scan budget | Writes before pause | First release | Tap or repeated key peak | Overlapping hold peak |
| --- | ---: | --- | ---: | ---: | ---: |
| 186 | 256 | Retain queue | 160 ms | 13,312 | |
| 196, 198, 200 | 256 | 1 | 11 ms | 13,862 | 14,249 |
| 197, 199, 201 | 256 | 2 | 9 ms | 13,711 | 14,103 |
| 192 | 171 | Retain queue | 160 ms | 10,913 | |
| 202, 204, 206 | 171 | 1 | 12 ms | 13,861 | 14,249 |
| 203, 205, 207 | 171 | 2 | 10 ms | 13,712 | 14,102 |

The first old snapshot adds six letters to the accepted chord. The next releases those letters. With one write allowed, recovery reconstructed the release on the commit turn. The letters stayed down for 10 simulated ms at 256 entries and 11 ms at 171 entries. With two allowed, USB accepted that release on the next turn, so the letters stayed down for 1 ms. A different backlog can contain two consecutive presses. Allowing a second write could expose another stale press, so the faster result depends on the input sequence.

All 12 restarts peaked in the commit turn when the writer also resumed. Each checked all 36 or 38 keyboard snapshots, including the fresh tap, a second press of an original chord key or the left hold across a right tap. Every Focus read completed with 3,565 bytes over 56 packets. Events grew by 20 bytes to 22,772 bytes. Painted traffic stack reached 8,388 bytes. Host tests cover two successive presses, accepted releases across sequence wrap, continuous modifiers, cancellation, reset and saturation. Saturation can still require retaining the queue.

Reproduce with `cargo xtask rearm --trace-expiry --trace-stack` and `cargo test --offline --locked -p dygma-neuron-wireless --features hid-tracking --lib --tests`. The scenario field `after` measures simulated turns since USB resumption. QEMU instruction counts do not establish physical timing margins.

## Fresh taps during expiry retries

At `9ab2d6f`, both scan budgets preserved a tap made during reconstruction. The host received the 32 original releases followed by the new press and release. The matched controls in cases 156 and 168 discarded the tap. Preserving it added one simulated millisecond to the first original release. Keep this experimental. The default and optional reboot images still retain the backlog.

The [tracker](../keyboards/dygma/defy/neuron-wireless/src/tracked.rs) takes a snapshot of the keyboard state and release log length when the caller starts capture. The capture guard spans both attempts. Only releases before that boundary enter the old filter. After reconstructing the accepted chord, the tracker applies changes between successive captured bitmaps, so an earlier unaccepted hold cannot appear in the middle of a new tap. A final yield allows SPI and USB service before replacing the queue. Dropping the guard, a USB acceptance or a reset invalidates outstanding work.

### Results with both sockets and Focus active

The [guest](../keyboards/dygma/defy/neuron-wireless/examples/rearm/retry.rs) uses the [same timing model](#scan-budgets-and-first-accepted-release) as the earlier scan comparison. Each recovery turn includes paired foreground reads and a 64 byte Focus packet. A new tap during reconstruction brings the release log to 512 entries. The first attempt stops, and a single retry starts with capture still active. Peak waits count guest instructions through the second SPI release store. Times measure simulated milliseconds from the first poll until the mock writer accepts the first original chord release.

| Cases | Scenario | 256 peak | 171 peak | First at 256 | First at 171 | Keyboard reports |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| 184, 190 | Fresh tap | 13,310 | 11,931 | 12 ms | 14 ms | 34 |
| 185, 191 | Fresh hold | 13,310 | 12,306 | 8 ms | 9 ms | 34 |
| 186, 192 | USB progress during retry | 13,310 | 10,912 | 164 ms | 165 ms | 194 |
| 187, 193 | Left hold across right tap | 13,310 | 12,322 | 12 ms | 14 ms | 36 |
| 188, 194 | Release log overflow | 13,310 | 10,912 | 164 ms | 165 ms | 194 |
| 189, 195 | Tap an original chord key again | 13,310 | 11,931 | 12 ms | 14 ms | 34 |

The guest compared every keyboard bitmap, including the left hold during both right key transitions. It checked that all keys finished up, the release log emptied and every Focus read completed with 3,565 bytes in 56 packets. USB progress and overflow preserved the original queue, so 160 stale snapshots preceded the first original release. These timings depend on simulated poll order and cadence.

Capture holds up to four changed keyboard reports. Staging reserves 932 bytes for encoded changes and retains at most 232 released bits. Exceeding any limit abandons recovery without cancelling the pending write. Events grew by 164 bytes to 22,752 bytes and the new retry cases used 8,380 bytes of painted traffic stack. Host tests cover two fresh taps, a continuous modifier, a stale hold, sequence wrap, all keys initially up, reset, cancellation, fresh input during the final yield and both staging limits.

Reproduce with `cargo xtask rearm --trace-expiry --trace-stack` and `cargo test --offline --locked -p dygma-neuron-wireless --features hid-tracking --lib --tests`. The new guest cases print `preserve=true`.

## Scan budgets and first accepted release

At `230ab19`, **171 entries per scan** gave the lowest scan peak among the schedules that avoided stale replay when USB resumed at 7 simulated ms. It took one extra turn compared with 256 entries. Both 171 and 192 took three scans, but 171 distributed the work more evenly. Use 171 as the next experimental comparison point. Keep production retention unchanged because retrying expiry can discard a fresh tap.

The [retry replay](../keyboards/dygma/defy/neuron-wireless/examples/rearm/retry.rs) starts with 32 accepted keys including usages 220 and 221, 511 release entries and a blocked HID write. After a simulated second of blockage, each turn advances the clock by 1 ms. Both sockets request foreground reads together before each recovery poll. The guest polls recovery, then USB, then services the sockets. Each recovery turn sends 64 bytes of a Focus read. The [counter](../tools/qemu-trace/src/bin/rearm-count.rs) counts guest instructions from the leading handler to each release store. Scan peaks below use the quiet run. Overall peaks include all six scenarios per budget and exclude the subsequent drain.

| Cases | Entries | Scan peak | Overall peak | Quiet first release | USB resumes at 7 ms | Retry first release |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 154 to 159 | 256 | 13,320 | 13,320 | 7 ms | 7 ms | 11 ms |
| 160 to 165 | 192 | 11,466 | 12,316 | 8 ms | 8 ms | 13 ms |
| 166 to 171 | 171 | 10,912 | 12,316 | 8 ms | 8 ms | 13 ms |
| 172 to 177 | 128 | 9,736 | 12,316 | 9 ms | 167 ms | 15 ms |
| 178 to 183 | 64 | 7,944 | 12,317 | 13 ms | 167 ms | 23 ms |

Times start at the first recovery poll and end when the mock USB writer accepts the first release of the original chord. Quiet and successful retry runs unblock USB on the turn after commit. The fixed resume runs make the pending write ready at 7 ms regardless of recovery progress. At 171 and 192 the commit cancels it on that very turn. At 128 and 64 the old write succeeds before commit, invalidating the scan. The queue then delivers 160 stale snapshots before the first chord release. The boundary depends on polling order and cadence. These times cannot predict hardware USB latency.

### Fresh input during reconstruction

Each block runs Quiet, Hold, Retry, Progress, Retain and Deadline in that order. Fresh input arrives on socket two after staging eight releases. A held key survives the rescan and follows all 32 ordered releases. A complete tap fills the last release slot and invalidates the staged result.

* **Retry** immediately starts a new scan while USB stays blocked. The new filter treats the tap as stale, delivering only the 32 chord releases. Every budget loses the tap.
* **Progress** makes the old write ready during the first retry scan. **Retain** unblocks the writer instead of retrying. Both preserve the tap and deliver all 194 keyboard reports. The first chord release trails USB resumption by 160 turns.

The guest checks every keyboard bitmap, an empty release log and all keys up. Each Focus read finishes with 3,565 bytes in 56 packets. The retry harness used up to 7,968 bytes of painted traffic stack. Reproduce with `cargo xtask rearm --trace-expiry --trace-stack`. The `retry case` lines show paired instruction counts. The scenario lines show simulated turns, USB resumption and first acceptance.

## Compact release groups and full width reports

At `5ef6067`, the [tracker](../keyboards/dygma/defy/neuron-wireless/src/tracked.rs) reduced temporary report storage from **6,960 to 696 bytes**. The painted traffic stack fell from 12,084 to 5,844 bytes in the QEMU replay. Events grew by 32 bytes to 22,588. The release images still use the normal queue without timed expiry.

The tracker stores a tag followed by the index and new value of each changed keyboard byte. It combines changes to the same byte within one release group. At most 232 accepted bits can release once each, so even separate releases need at most 232 three byte records. A single group covering all 29 payload bytes needs 59 bytes. A successful commit seeds the [reader](../keyboards/dygma/defy/neuron-wireless/src/reports.rs) with the last keyboard state accepted by USB. The reader applies one complete group per report. Another expiry starts from the last successful write even if the reader already decoded a pending report.

### SPI wait with 32 accepted keys

Each row covers simultaneous reads and the six staggered finalisation cases with 511 logged releases. Both sockets also request foreground reads together on each USB turn while the keyboard reports drain. All measured turns advance a `colormap.map` read by 64 bytes. Each read finished with 3,565 bytes over 56 packets. Report order and all 30 wire bytes were checked. The wide mapping places usages 220 and 221 on the last two keys released. In the control this forces 30 byte FIFO records up to the final all up snapshot. The compact mapping uses 16 byte records.

| Cases | Mapping | Reports | Control peak | Staging peak | Commit peak | Drain peak | Overall peak |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 112 to 118 | Compact | 32 | 64,840 | 6,372 | 12,066 | 7,196 | 13,329 |
| 119 to 125 | Compact | 2 | 18,998 | 7,154 | 11,981 | 7,412 | 13,329 |
| 140 to 146 | Wide | 32 | 67,301 | 6,372 | 12,073 | 7,203 | 13,328 |
| 147 to 153 | Wide | 2 | 19,588 | 7,154 | 11,988 | 7,436 | 13,328 |

Counts are guest instructions through each socket's release store. Controls use the original single final poll after two scans in cases 77 to 90 and 126 to 139. The staged path yields after at most eight complete groups, then commits in a separate poll. With either mapping, scanning the log still produced the largest delay. The two report cases release 16 keys per half. Host tests separately cover 232 releases in one group or individually, FIFO wraparound, repeated expiry, cancellation, saturation and USB progress. Those extreme group sizes have no measured hardware timing.

Run `cargo xtask rearm --trace-expiry --trace-stack` in the cached shell. Read `expiry` for scans, `rebuild` for staging, `chord` for each socket's finalisation wait and `unblock` for drain peaks. Staggering only applies during finalisation. These measurements exclude Nordic peripheral timing and physical USB acknowledgement latency.

## Bounded report reconstruction

At `2acfcd9`, staging eight reports per poll reduced the worst SPI wait for 32 individual releases from **64,858 to 13,329 guest instructions**. The slowest poll was now a scan of 256 log entries. Recovery took seven polls instead of three. Keep this prototype behind `hid-tracking`. Its temporary buffer raised painted traffic stack use from 5,084 bytes in the previous guest to 12,084 bytes.

Cases 91 to 125 repeat [the larger chord experiment](#finalisation-with-larger-chords) with 511 entries, both sockets and a 64 byte Focus packet per turn. Cases 56 to 90 provide matched controls in the same binary. Each row takes the largest wait across simultaneous requests and six staggered final polls, counting each staggered request from its own handler. Both sockets arrive together for the scan and reconstruction polls. The final column includes every recovery poll.

| Cases | Keys | Reports | Polls | Control peak | Reconstruction peak | Final poll peak | Overall peak |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 91 to 97 | 2 | 2 | 4 | 14,466 | 6,618 | 11,345 | 13,256 |
| 98 to 104 | 8 | 8 | 4 | 24,519 | 9,032 | 11,573 | 13,256 |
| 105 to 111 | 16 | 16 | 5 | 37,931 | 9,036 | 11,877 | 13,256 |
| 112 to 118 | 32 | 32 | 7 | 64,858 | 9,035 | 12,485 | 13,329 |
| 119 to 125 | 32 | 2 | 4 | 18,986 | 7,218 | 11,975 | 13,329 |

The [tracker](../keyboards/dygma/defy/neuron-wireless/src/tracked.rs) stages complete release groups in the FIFO's compact format. The original queue and pending USB write stay intact across yields. USB progress, reset, an incomplete history or an additional release during reconstruction abandons the staged data. A successful commit cancels the pending write, rescans live keys and copies the replacement reports into the queue. Fresh presses wait for USB progress. Each simulated Focus read completed with 3,565 bytes in 56 packets. All recovered keyboard snapshots matched in order.

The future reserves 6,960 bytes for up to 232 full width reports even when the replay selects the control path. Events still occupies 22,556 bytes. Host tests cover all 232 individual releases, sequence wrap, grouped releases, fresh input, cancellation, pending writes, reset and saturation. The QEMU timing cases use compact records and at most 32 keys. Before deployment, investigate reducing scratch space and measure the final copy with full width reports. The limit of eight counts reports, so a single large release group can still involve many bits.

Reproduce with `cargo xtask rearm --trace-expiry --trace-stack`. Use the `rebuild` lines for reconstruction, `chord` waits for finalisation and `expiry` scan counts for filtering. These are emulated instruction counts only.

## Finalisation with larger chords

At `54e61c5`, the slowest request waited **64,807 guest instructions** for SPI rearming. The slowest scan of the release log took 13,626. The remaining delay came mainly from rebuilding ordered keyboard reports in the final poll. Keep tracked expiry experimental and test yielding between complete reports. Combining distinct releases would change what the host sees.

The [chord replay](../keyboards/dygma/defy/neuron-wireless/examples/rearm/chord.rs) splits the accepted keys evenly across both sockets, blocks HID and fills the log to 511 entries with stale taps followed by releases of the accepted keys. Individual releases alternate between halves starting on the left. The grouped control releases the entire left half and then the entire right half. Both 32 key cases retain the same 32 release entries. Only the grouping differs.

After a simulated second the guest scans at most 256 entries per poll and finalises on the third poll. Each poll advances a `colormap.map` read by 64 bytes before servicing foreground SPI reads. The guest checks the final length of 3,565 bytes and 56 packets, compares every recovered keyboard report byte for byte and requires an empty release log and no held keys. The largest painted traffic stack was 5,084 bytes.

| Cases | Accepted keys | Release reports | Final poll alone | Socket 1 together | Socket 2 together | Worst staggered wait |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 56 to 62 | 2 | 2 | 8,799 | 13,496 | 14,317 | 14,415 |
| 63 to 69 | 8 | 8 | 18,852 | 23,549 | 24,370 | 24,468 |
| 70 to 76 | 16 | 16 | 32,265 | 36,962 | 37,783 | 37,880 |
| 77 to 83 | 32 | 32 | 59,192 | 63,889 | 64,710 | 64,807 |
| 84 to 90 | 32 | 2 | 13,379 | 18,076 | 18,897 | 18,995 |

The first case in each row has simultaneous arrivals. The final poll column counts between the commit markers in that case. Both socket columns count from the first handler entry through each TASKS_RELEASE store, including the Focus poll. Without expiry, paired reads took 4,878 to 4,879 and 5,699 to 5,700 instructions. Warm status polls rearmed directly in the handlers at 182 and 400.

### Staggered reads during 32 individual releases

| Second arrival target | Socket 1 first | Socket 2 late | Socket 2 first | Socket 1 late |
| ---: | ---: | ---: | ---: | ---: |
| 10% | 63,986 | 58,623 | 64,807 | 57,802 |
| 50% | 63,986 | 34,943 | 64,807 | 34,122 |
| 90% | 63,985 | 11,267 | 64,806 | 10,446 |

The first socket interrupts before finalisation. A one shot SysTick pends the other socket partway through it. The bridge services socket one first in either direction. The [counter](../tools/qemu-trace/src/bin/rearm-count.rs) checks handler order and the second entry position within three percentage points of the target. Read the `chord case` waits from each socket's own handler entry. The `expiry case` counts share the leading handler origin. The staggered measurements include the timer stimulus and second interrupt. QEMU guest instructions cannot establish physical timing margins.

Run `cargo xtask rearm --trace-expiry --trace-stack` in the cached development shell. Cases 56 to 90 use QEMU instruction counting with shift 3. Recalibrate SysTick from the simultaneous spans if code generation changes the arrival positions.

## SPI rearming during tracked expiry

At `ca218aa`, **two batches of 256 entries with a separate final poll** gave the lowest peak delay among the tested schedules at 511 releases. The second socket rearmed after 14,269 guest instructions at worst, down from 146,482 for the original tracker. Both default and optional release images keep their [previous hashes](memory.md#focus-candidate). This experiment only runs in the replay.

### Measurement

Run `cargo xtask rearm --trace-expiry --trace-stack` offline. The [guest](../keyboards/dygma/defy/neuron-wireless/examples/rearm/expiry.rs) first delivers Escape and Backspace, blocks HID IN and alternates groups of up to six letters on both sockets. Each released bit occupies one log entry. Escape and Backspace release last. After one simulated second the guest polls the expiry future once per turn. Each turn also sends a 64 byte Focus packet from a `colormap.map` read and services both sockets. Every read finished with 3,565 bytes across 56 packets.

The [counter](../tools/qemu-trace/src/bin/rearm-count.rs) starts at entry to the first SPI handler for simultaneous requests and counts through each store to TASKS_RELEASE. A pair of warm status polls took 182 and 400 instructions in the interrupt handlers. The matched foreground control uses paired read requests immediately before a Focus poll with no expiry. These took 4,880 and 5,701 instructions. For the timed requests the guest runs one expiry step before that Focus poll, then services the waiting sockets. The table shows the peak cumulative counts for the two sockets at 511 entries. Turns exclude the controls.

| Case | Entries per poll | Final work | Turns | Socket 1 | Socket 2 |
| ---: | --- | --- | ---: | ---: | ---: |
| 44 | Original replay | Together | 1 | 145,661 | 146,482 |
| 51 | 512 | Together | 1 | 28,313 | 29,134 |
| 52 | 256 | Together | 2 | 20,869 | 21,690 |
| 45 | 128 | Together | 4 | 17,157 | 17,978 |
| 46 | 64 | Together | 8 | 15,301 | 16,122 |
| 47 | 32 | Together | 16 | 14,373 | 15,194 |
| 48 | 16 | Together | 32 | 13,909 | 14,730 |
| 53 | 256 | Separate | 3 | 13,448 | 14,269 |

The [new scan](../keyboards/dygma/defy/neuron-wireless/src/tracked.rs) keeps only the first release of each accepted keyboard bit, including modifiers. Case 51 isolates the gain from filtering alone. The original queue stays intact across yields. The final step commits the filtered log, cancels the pending write, rescans the matrix and reconstructs reports. With separate final work the slowest scan reached the second release in 13,224 instructions. Reducing the batch to 16 with final work in the same poll still took 32 turns and reached a higher peak. The delay sums in the trace include a separate pair of requests and a Focus packet per turn.

### Capacity and cancellation

* With all 512 entries occupied, cases 49 and 54 preserved both keyboard releases. The second socket peaked at 15,122 instructions for batches of 32 and 14,261 for batches of 256 with separate final work.
* At 513 releases, case 50 refused expiry. Case 55 started with 511 and released two more keys on socket two between batches. It abandoned the partial scan. Both cases replayed all 174 keyboard snapshots in order, including the pending write, and cleared the incomplete flag only after the final release was accepted. This fallback can replay stale taps.
* Host tests check a release group spanning a yield, new input before the final poll, USB progress and session reset. A successful write or reset invalidates the previous scan. Run `cargo test --locked -p dygma-neuron-wireless --features hid-tracking --lib --tests`.

The tracked guest used 22,556 bytes for Events and up to 5,076 bytes of painted traffic stack in these cases. Only two accepted keys needed separate releases. See [larger chords](#finalisation-with-larger-chords) for the effect of additional reports and staggered arrivals.

## Tracking accepted key releases

At `0f3a711` the [tracker](../keyboards/dygma/defy/neuron-wireless/src/tracked.rs) fixed the repeated Backspace and merged releases seen with [timed recovery](#timed-hid-recovery) in the tested cases. The one second deadline still belongs to the [QEMU replay](../keyboards/dygma/defy/neuron-wireless/examples/rearm/profile.rs). Both normal firmware images keep the [previous hashes](memory.md#focus-candidate) and retain the backlog.

The tracker records each falling keyboard bit with the sequence number of its snapshot. The [HID sender](../keyboards/dygma/defy/neuron-wireless/src/lib.rs) advances the accepted keyboard state only after a successful keyboard write. The pending write stays in that history. Multiple bits released in one snapshot stay together.

At expiry the prototype cancels the pending write, cancels macro playback and rescans the matrix. Starting from the last accepted keyboard bitmap, it removes released bits in order. Unseen presses cannot enter this sequence. A key held continuously stays down. Until the first successful HID write, the prototype continues to queue releases and remembers only the latest state for new presses. It then appends that state if it differs from the queued result. A second expiry can process the replacement reports again.

### Comparison on both SPI sockets

The [14 ten second stalls](../keyboards/dygma/defy/neuron-wireless/examples/rearm/stall.rs) and [17 shorter cases](../keyboards/dygma/defy/neuron-wireless/examples/rearm/policy.rs) run under all three policies. Latency is from a fresh physical key edge to mock USB acceptance in simulated milliseconds.

| Observation | Retention | Timed recovery | Tracked recovery |
| --- | --- | --- | --- |
| Fresh key wait over 14 long stalls | 2 to 306 ms | 3 to 5 ms | 3 to 5 ms |
| Three stale A taps before two releases, either order | Taps replay, order intact | Releases merge | Taps discarded, order intact |
| Backspace held past expiry | One press | Extra press | One press |
| Escape pressed again, released before USB resumes | Replays second press | Replays second press | Drops second press |
| Escape pressed again and still held on resume | Delivers second press | Delivers second press | Delivers second press |
| Both keys held through three expiries | Replays both stale taps | Repeats chord and replays last tap | Holds chord, drops both taps |

In case 16 the host accepted Escape and Backspace before the stall. A taps at 10 and 3,300 ms finished before USB resumed at 3,510 ms. With tracking, the next keyboard reports were Backspace alone and all keys up after physical releases at 3,700 and 3,800 ms. All cases finished clear. The 999 and 1,000 ms boundary, macro cancellation and single Layer Lens releases matched the earlier timeout. Interrupted macro playback still loses its unfinished actions.

### Cost and limits

The ARM `Events` value grew from 20,388 to 22,552 bytes. The release log holds 512 individual bit changes. If it fills, the prototype skips expiry until USB accepts the last incompletely recorded snapshot or the queue resets. Existing scan overflow recovery can still discard transitions. The maximum painted traffic stack in the long stalls was 4,316 bytes for retention, 4,456 for timed recovery and 4,496 for tracking. These are replay figures.

Run `cargo xtask rearm --trace-stack` and `cargo test --locked -p dygma-neuron-wireless --features hid-tracking --lib --tests` offline. Host tests cover grouped modifier and bitmap releases, sequence wrap, partial acceptance, repeated expiry, deferred presses and log saturation. The whole log can be processed in one poll. Measure that cost against SPI arrivals before considering deployment. Real endpoint cancellation and host key repeat remain unverified.

## Timed HID recovery

Keep backlog retention in production. In the [QEMU comparison](../keyboards/dygma/defy/neuron-wireless/examples/rearm/policy.rs) at `c4fb4b5`, expiry reduced the worst fresh key wait from 306 to 5 simulated ms but could generate a second Backspace press. Both release firmware images retained their [previous hashes](memory.md#focus-candidate).

The [experimental build](../tools/xtask/src/rearm.rs) uses `rearm-recovery`. Only the replay calls the [expiry hook](../keyboards/dygma/defy/neuron-wireless/src/lib.rs). The mock records the last keyboard snapshot accepted by USB and the currently blocked write. The first blocked poll starts the clock. On the first USB poll at least 1,000 ms later, expiry takes priority over accepting that write. A replacement write starts its own clock. The timeout is a trial value. A sparse polling schedule can delay expiry.

The prototype checks the pending record and up to four queued records for the first release of a key that USB had accepted. Intersecting that snapshot with the accepted keys excludes new presses. It cancels the pending write and clears the queues. Any intermediate release goes before the usual neutral reports, macro cancellation, Lens resynchronisation and matrix rescan. The mock can cancel a write before acceptance. No test here establishes whether a real endpoint has already committed a packet.

### Ten second stalls

Both SPI sockets ran the [same 14 mixed width cases](#prolonged-hid-stalls) under each policy. Each row covers both release orders. All waits are simulated milliseconds from fresh input to its accepted keyboard report.

| Short taps | Wide taps | Fresh arrival turn | Retain | Expire |
| ---: | ---: | ---: | ---: | ---: |
| 50 | 100 | 0 | 306 | 5 |
| 51 | 100 | 0 | 5 | 5 |
| 51 | 100 | 1 | 4 | 4 |
| 51 | 100 | 2 | 306 | 3 |
| 52 | 100 | 2 | 2 | 3 |
| 51 | 101 | 2 | 4 | 3 |
| 52 | 101 | 2 | 5 | 3 |

Expiry always delivered the remaining high usage, then all keys up, then three auxiliary reports before the fresh tap. It discarded the intervening taps and second chord. Retention replayed the intact backlog or used the existing overflow path. A short wait after overflow can mean the two releases merged.

### Pending writes, macros and Layer Lens

The 13 additional cases per policy use both sockets. The replay checks the ordered keyboard bitmaps and Lens packets, counts auxiliary reports and verifies a final clear keyboard. Passing these checks includes reproducing the two known failure modes.

* At 999 ms both policies delivered Escape and Backspace in order. At 1,000 ms the prototype cancelled the pending Escape and dropped the queued tap. Retention delivered both.
* A physical macro trigger holds an overlay and A, waits two seconds, releases both and taps B. The opposite hand taps Backspace. Retention completed playback. Expiry cancelled the unfinished macro, including B. When A and the overlay were already accepted, A cleared before one matching overlay release. A blocked overlay press produced no unmatched release.
* Physical overlay holds and momentary layer changes behaved similarly. Expiry returned a delivered hold or layer to zero once. Undelivered pairs disappeared together.
* With Escape and Backspace already accepted, one queued A tap ahead of their releases defeated a trial that examined only the pending write. Looking ahead four records preserved both release orders. Three A taps pushed the first release beyond that bound and the host received a single neutral snapshot.
* A Backspace held through expiry was released by the neutral snapshot and pressed again by the rescan. This happened even when it was physically released at 1,200 ms, before USB resumed at 1,510 ms. Retention preserved the original hold in these cases.

Run `cargo xtask rearm --trace-stack` in the cached shell. The 14 mixed width profiles used up to 4,300 bytes of painted traffic stack with retention and 4,448 with expiry. The figures include test state. The next experiment should track releases of accepted usages as they arrive, preserve continuous holds and check the latest state before submitting a replacement write. Increasing the lookahead alone cannot prevent repeat presses.

## Prolonged HID stalls

At `543cb0b` the [stall replay](../keyboards/dygma/defy/neuron-wireless/examples/rearm/stall.rs) blocks HID IN for ten simulated seconds while USB stays configured. Both SPI sockets stay active. The host first sees keypad usages 220 and 221 held together. During the block the halves release both, alternate Escape and Backspace taps, press both high usages again and continue tapping. Each tap creates two snapshots, 16 bytes each without the high usages and 30 each with them. Unchanged key frames every 200 ms during pauses keep both links alive. The final two releases occur at guest offsets 8,000 and 8,010 ms. Both release orders run separately.

The mock accepts one HID write per millisecond after the stall. Arrival is the turn when a new Escape press reaches SPI before USB runs, starting at zero. Escape releases on the next turn. Wait measures from that press to the accepted keyboard report. Every keyboard bitmap and its delivery turn are checked, including the final all clear.

| Short taps | Wide taps | Blocked edges | Arrival (ms) | Recovery triggered by | Keyboard snapshots before fresh press | Fresh wait (ms) |
| ---: | ---: | ---: | ---: | --- | --- | ---: |
| 50 | 100 | 306 | 0 | None | All 306 | 306 |
| 51 | 100 | 308 | 0 | Fresh press | Neutral | 5 |
| 51 | 100 | 308 | 1 | Fresh press | Pending release, neutral | 4 |
| 51 | 100 | 308 | 2 | None | All 308 | 306 |
| 52 | 100 | 310 | 2 | Second release | Neutral | 2 |
| 51 | 101 | 310 | 2 | First release | Neutral, remaining key, neutral | 4 |
| 52 | 101 | 312 | 2 | Last tap release under chord | Neutral, both keys, remaining key, neutral | 5 |

The [pipe](../keyboards/dygma/defy/neuron-wireless/src/reports.rs) has no age limit. For 308 edges the first release is pending outside the pipe. The other 307 snapshots use 7,754 bytes, leaving 246. Accepting the pending report leaves that unchanged. On the next turn the writer takes a 16 byte neutral record, leaving 262 bytes. That clears the 260 byte scan threshold. The same input can therefore either discard the old taps or replay all 151 of them depending on one USB turn.

At 52 short and 100 wide taps the pipe uses exactly 7,740 bytes before the first final release. That release fits. The next scan sees only 230 bytes free and [recovery](../keyboards/dygma/defy/neuron-wireless/src/lib.rs) discards the intermediate state. The host sees both keys released together. With 51 short and 101 wide taps recovery starts one release earlier and can reassert the remaining key after neutral. Neither outcome guarantees independent releases. Recovery also sends three nonkeyboard reports. Cancelling a pending write in the first unblocked turn costs another turn.

This investigation leaves production behaviour unchanged. Preserving every tap can delay fresh input and replay actions long after release. Discarding stale taps needs a separate policy for the last state accepted by USB, pending writes and still held keys. The simulation cannot establish host key repeat behaviour or a safe expiry time.

Run `cargo xtask rearm --trace-stack` offline. The 14 stall cases use 4,308 bytes of painted traffic stack including expected states. The 13 drain cases use 3,724 with 3,752 sampled for the 240 report case at 2 ms. Setup uses 7,112. These are guest measurements only.

## Compact keyboard records

At `abc3f44`, the [8,000 byte pipe](../keyboards/dygma/defy/neuron-wireless/src/reports.rs) uses the constant keyboard ID slot for a private length tag. Each snapshot takes 16 bytes when usages 112 and above in the bitmap are clear, otherwise 30. Both widths preserve the modifier byte. The reader restores the ID and any omitted zeros before USB sees the 30 byte report. No snapshot depends on a previous write. Other HID records retain their existing format.

The [drain replay](../keyboards/dygma/defy/neuron-wireless/examples/rearm/profile.rs) starts with one blocked write and 247 queued reports. Both SPI sockets alternate through 320 more transitions at one per simulated millisecond while Focus reads colour tables. USB accepts one HID write per turn. The scheduler still offers Lens a turn after four ordinary writes.

| Storage in bytes | Binding | Lens events | Longest Lens wait (ms) | Key mean (ms) | Key p95 and max (ms) | Last key (ms) |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| 31 original | Overlay | 8 | 324 | 253.83 | 256 | 575 |
| 30 fixed | Overlay | 8 | 7 | 256 | 256 | 575 |
| 30 fixed | Overlay | 16 | 163 | 262.05 | 264 | 583 |
| 16 or 30 | Overlay | 8 | 7 | 256 | 256 | 575 |
| 16 or 30 | Overlay | 16 | 7 | 263.85 | 264 | 583 |
| 16 or 30 | Momentary layer | 8 | 7 | 256 | 256 | 575 |
| 16 or 30 | Overlay with keypad usages 220 and 221 | 8 | 7 | 256 | 256 | 575 |

The fixed trial always used the full width in `try_keyboard`. The shorter format leaves room for earlier notifications even at twice the rate. This moves some keyboard reports later. The maximum delivered hold to release gap was five turns in every row. With the keypad bindings, three of every four snapshots need the full width. Sustained high usages or mixed traffic can still exhaust the reserve. These measurements do not guarantee a deadline on hardware.

Two offline runs of `cargo xtask rearm --trace-stack` matched across 13 profiles and 39 timing cases. Each run checked 6,352 keyboard reports and 128 ordered Lens events. All 125 Focus reads completed within 57 turns. Paired READY and DATA second releases remained at 427 and 401 thread instructions. The short burst's first and last keyboard writes reached 29,999 and 73,811 instructions. See [memory and stack](memory.md#focus-candidate).

The [host tests](../keyboards/dygma/defy/neuron-wireless/tests/usb/typing.rs) check both Ctrl and P release orders around a Lens pair with 248 blocked reports. Without Lens they preserve 482 reports including the two releases. At 242 intervening Escape taps the scan reserve triggers recovery while the chord is held. The test checks neutral reports, chord restoration and independent releases. A longer queue can replay older taps after a stall. The pipe tests also wrap both widths between raw, macro Lens and system reports and reject partial writes.

## Bounded Layer Lens scheduling

At `95937d1`, the [HID sender](../keyboards/dygma/defy/neuron-wireless/src/lib.rs) offers a waiting Lens event a turn after four successful ordinary writes. When the report pipe is empty, Lens can go immediately. A pending USB write always keeps its place. The [queue guards](lighting-hid.md#rust-usb-delivery) defer Lens for older macro notifications and low space. Actual latency also depends on USB availability.

Run `cargo xtask rearm --trace-stack` offline. The [ten cases](../keyboards/dygma/defy/neuron-wireless/examples/rearm/profile.rs) delivered all 4,648 keyboard reports and 96 Lens notifications per run. All 107 Focus colour reads completed within 57 turns. The first six cases match the [keyboard priority baseline](#draining-hid-during-active-typing). Times are simulated milliseconds, with one HID write available per turn. Key latency covers the 320 new transitions per case.

| Initial reports | Key interval | Lens events | Key p95 | Key max | Lens max | Largest press to release gap |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 0 | 2 | 8 | 0 | 0 | 1 | 4 |
| 120 | 2 | 8 | 106 | 122 | 5 | 5 |
| 240 | 4 | 8 | 194 | 242 | 4 | 8 |
| 240 | 2 | 8 | 228 | 244 | 5 | 5 |
| 240 | 1 | 8 | 248 | 248 | 7 | 5 |
| 0 | 1 | 8 | 8 | 8 | 7 | 5 |
| 248 | 1 | 8 | 256 | 256 | 324 | 5 |
| 120 | 2 | 16 | 108 | 124 | 5 | 5 |
| 0 | 1 | 16 | 16 | 16 | 7 | 5 |
| 240 | 2 | 8 layer changes | 228 | 244 | 5 | 5 |

Each case alternates both sockets, verifies the full bitmap and checks each notification in order. The last case uses momentary layer key `17451` with transparent upper layers. The others use overlay hold `54114`. These are raw HID notifications. The replay does not measure physical LED updates.

With 240 waiting and a new transition every 2 ms, limits of four, eight and sixteen ordinary reports gave maximum Lens waits of 5, 13 and 29 ms. Keyboard p95 was 228 ms for all three and keyboard catch up took 495, 493 and 491 ms respectively. Four gave the shortest Lens wait at the same keyboard p95 and maximum. Under [keyboard priority](#draining-hid-during-active-typing) Lens waited 481 ms, keyboard p95 was 224 ms and catch up took 479 ms. To repeat the comparison change `REPORTS_BEFORE_LENS` in the [scheduler](../keyboards/dygma/defy/neuron-wireless/src/lens.rs) and rerun the same profiles.

With 31 byte records, 248 reports and one new transition every millisecond the pipe could not safely give up every fifth write. The first trial allowed a hold through and then delayed its release until typing stopped. Requiring space for two incoming keyboard records before the hold kept the pair within five turns of each other. Continuous saturation can still defer Lens indefinitely.

Two runs matched across the ten profiles and 39 timing cases. Paired READY and DATA releases stayed at 427 and 401 thread instructions. The shorter burst delivered the first and last keyboard writes at 30,389 and 74,899 instructions. See the [stack and image results](memory.md#focus-candidate).

## Draining HID during active typing

At `601f1de` the [drain replay](../keyboards/dygma/defy/neuron-wireless/examples/rearm/profile.rs) delivered all 2,760 keyboard reports and 48 Layer Lens reports across six cases. **Layer Lens can starve while the keyboard queue stays nonempty.** Even with no initial backlog, one new keyboard report per USB opportunity held the first Lens notification until typing stopped. This measures raw HID delivery. It does not measure the time until the halves display new colours.

| Initial reports | New key interval (ms) | Keyboard caught up (ms) | New key mean (ms) | New key p95 (ms) | New key max (ms) | Lens max (ms) | Focus reads |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 0 | 2 | 0 | 0 | 0 | 0 | 1 | 12 |
| 120 | 2 | 239 | 22.7 | 104 | 120 | 241 | 12 |
| 240 | 4 | 319 | 30.4 | 192 | 240 | 321 | 23 |
| 240 | 2 | 479 | 90.4 | 224 | 240 | 481 | 12 |
| 240 | 1 | 559 | 240 | 240 | 240 | 560 | 6 |
| 0 | 1 | 0 | 0 | 0 | 0 | 320 | 6 |

Each guest blocks HID while alternating Escape and Backspace edges on the two sockets, one per simulated millisecond. The initial count includes the pending write. The mock host then accepts one HID write per millisecond starting at turn zero. A further 320 edges alternate sockets at the stated interval. A second left key mapped to `54114` adds four Lens presses and releases. The replay checks every keyboard bitmap and Lens packet, including final releases. Each socket uses the ARM SPIS handlers with preflight, request, grant poll, DATA and confirmation. The bridge also services housekeeping.

Times are simulated USB poll intervals. A zero means the mock accepted a report in the same turn as the SPI packet. Initial reports each waited the length of the stall. The table counts only newly arriving keys for latency and uses nearest rank for p95. Catch up is the first turn when all keys submitted so far have reached HID. At the highest rate with a backlog this happens after input stops. The original sender polled queued reports before Lens on every write. See the [bounded scheduler](#bounded-layer-lens-scheduling) for the current behaviour.

All 71 `colormap.map` reads finished. The longest took 57 turns including the request. The replay checks input consumption, 56 CDC writes and 3,565 output bytes per read. It leaves payload verification to the host tests. The USB and socket futures are polled manually inside an Embassy thread task. This simulation does not include physical USB polling jitter or real DMA time.

Run `cargo xtask rearm --trace-stack` in the cached shell. The [stack measurements](memory.md#hid-drain-stack-measurements) use a separate QEMU guest for each case. The trace option also streams register samples for the 240 report case at 2 ms. Two runs matched. The 39 instruction cases still reached the second release at 427 for paired READY polls and 401 for paired DATA on the thread executor. The shorter burst reached the first and last keyboard writes at 30,213 and 74,449 guest instructions.

## HID queue and pending writes

Run `cargo xtask rearm` offline. The [stock guest](../keyboards/dygma/defy/neuron-wireless/examples/rearm/stock_hid.rs) at `95456f8` runs code from the pinned 2.6.0 HEX. The [host test](../keyboards/dygma/defy/neuron-wireless/tests/usb/typing.rs) feeds equivalent key changes through the Rust bridge and Embassy USB. P is pending when Ctrl joins it on the other half. Escape taps alternate under both held keys, then either Ctrl or P releases first. Each accepted report is checked byte for byte.

| Blocked input | Stock in QEMU | Rust with mock USB |
| --- | --- | --- |
| 119 taps, 242 reports | Retried P on every busy attempt, then drained all 242 in order | Delivered all 242 in order |
| One more press after those 242 | Lost the first 19 bytes of the oldest record | Fits within the tested 250 report capacity |
| 123 taps, 250 reports | Beyond the intact FIFO limit | Delivered all 250 in order |
| 125 taps, 254 reports | Beyond the intact FIFO limit | Recovery on report 252, then both releases in order |

The stock guest calls FIFO configuration at `0x30D88`, enqueue at `0x4C754`, send at `0x4C7DC` and peek at `0x30E80`. The release sets depth 8,000 at `0x4C906` with overwrite enabled and byte elements. Buffer `0x2001B304` ends at FIFO state `0x2001D244`. Only this guest stubs the USB mounted and suspended queries, BLE connection and initialisation queries and USB report submission. USB stays active and BLE uninitialised. See the [tagged send conditions](bazecor-focus.md#macro-backpressure). No stock scanner or physical endpoint participates.

Stock stores a four byte header and 29 payload bytes. TinyUSB at Arduino `56f19f0`, submodule `492de6f`, corrects the read index on overflow in `src/common/tusb_fifo.c`. The 243rd record brings the total to 8,019 bytes. The guest verified the corrected cursor and four zero bytes where the next header should be. It stopped before sending that record. Subsequent host behaviour is unknown.

At `e962d66` the [Embassy pipe](../keyboards/dygma/defy/neuron-wireless/src/reports.rs) admits whole records. A byte stores length and the Layer Lens flag. The keyboard takes 31 bytes including report ID. One pending write sits outside the pipe. A scan requires room for four maximum records, so 250 queued keyboard records leave 250 bytes and trigger recovery on the next scan. The sender cancels an unsubmitted write, clears the queue, releases all report types and rescans. The test observes neutral reports, Ctrl, Ctrl+P, the surviving key and finally neither key. Earlier taps are lost at this limit. USB submissions already accepted cannot be withdrawn. [Mixed records](../keyboards/dygma/defy/neuron-wireless/tests/usb/main.rs) also wrap and reject partial writes.

The sustained replay below now delivers **91 of 91** long stall transitions per socket, up from seven. The short stall, separate release, lighting and Focus checks still pass. In the shorter manual burst the first keyboard write moved from 30,836 to 30,252 guest instructions and the eighth from 70,376 to 74,473. Paired thread releases remain 427 for polls and 401 for DATA. The [memory cost](memory.md#focus-candidate) is 6,976 additional static RAM bytes. These tests leave real USB timing and maximum stack use open.

## Sustained staggered traffic

At `6f6148f` the [QEMU replay](../keyboards/dygma/defy/neuron-wireless/examples/rearm/sustained.rs) alternates socket roles. One half writes 24 batches of four key slots and one batch of three. The other requests a lighting refresh and repeats the request after five reads. Both runs check all 25 packets in order against the Rust encoder, including the final effect and continuation flags. Each direction also checks the byte count of a 3,565 byte Focus colour read. The lighting fixture uses default colours.

The earlier two header slots could fill before DATA when a stock preflight preceded the request and grant poll. Even a serviced idle poll could occupy a slot until the next bank switch. Each socket now has three header slots. The task recycles them together under interrupt masking only when it has consumed every published header and the transfer is still active. It keeps waiting on the armed bank. A queued bank or unread header prevents reuse.

The replay inserts zero to three serviced idle polls. Every fifth batch latches the confirmation in the spare bank while END is masked, then checks reactivation and READY. Batches 11, 16 and 21 also withhold socket service from preflight through DATA. No extra bank is available if another transfer arrives before the task drains the handoff.

| Mock HID stall per socket assignment | Input transitions | Delivered transitions |
| --- | ---: | ---: |
| First two batches | 8 | 8 |
| Remaining batches | 91 | 7 |
| Separate final release | 1 | 1 |

The [report queue](../keyboards/dygma/defy/neuron-wireless/src/lib.rs) discards stale reports on overflow and rescans held keys. After the long stall the first keyboard report was neutral, the correct held key returned and its final release arrived. This lost 84 intermediate transitions on each side. The [pending write comparison](#hid-queue-and-pending-writes) supersedes this result.

Run `cargo xtask rearm`. Both builds repeated these results twice. The 39 timing cases retained the release counts below. Paired full transfers resumed the foreground at 442 thread and 30,982 interrupt instructions. The shorter manual burst released at 171 and 371 and delivered eight keyboard writes from 30,836 to 70,376 instructions. The sustained case counts transitions with basic block markers. It manually polls the futures, advances the simulated RTC by 33 ticks per scripted send and explicitly pends latched END. It measures neither physical spacing nor executor wake latency.

## Three consecutive transfers per socket

At `95c4155` both sockets can accept the stock [send request, grant poll and DATA](stock-half.md) before the async task runs. The previous implementation received the poll but left both sockets unarmed for the payload in this replay. The production build still uses the Embassy thread executor.

| Transfer | Stock single | Rust single, either port | Stock paired | Rust paired |
| --- | ---: | ---: | ---: | ---: |
| Steady READY poll | 310 | 182 | 310 / 663 | 182 / 427 |
| One key slot | 413 | 171 | 413 / 869 | 171 / 401 |
| Four key slots | 413 | 171 | 413 / 869 | 171 / 401 |

The 39 timing cases matched across two runs. Counts include the release store and start at the first handler entry. Adding 512 foreground NOPs left the paired counts unchanged. The interrupt executor build reached 433 for paired polls and 407 for paired data. For full transfers it delayed foreground resumption to 31,012 instructions versus 442 with the thread executor.

### Bounded handoff

At `95c4155` the [SPIS handler](../keyboards/dygma/defy/neuron-wireless/src/spis.rs) keeps up to two predictable two byte headers in separate Embassy signals. It reuses the current RX bank after saving each header. A third signal passes the completed bank to the async task. The consumer waits for each signal in order. Only bank completion advances the bank index. The ISR obtains the bank pointers and pending state in one critical section. An earlier channel experiment took 512 instructions for paired polls and 468 for paired data.

[Protocol tests](../crates/dygma-protocol/tests/spi.rs) check that a pending batch still allows a grant and wait poll while deferring the DATA acknowledgement to the controller. Idle polls recheck the outbound state each time. Reads, uncertain replies, overflow, startup polls and stale activity still take the deferred path. The [handoff replay](../keyboards/dygma/defy/neuron-wireless/examples/rearm/handoff.rs) verifies that an overflow latched after a bank completion survives a stale interrupt and delayed semaphore acquisition. This remains a bounded queue. Further traffic can still outrun the foreground task.

### USB and lighting replay

The [burst replay](../keyboards/dygma/defy/neuron-wireless/examples/rearm/burst.rs) invalidates an armed READY poll through USB session changes. Both ports wait for controller service and return DATA_READY. It then polls a Focus colour table read between paired write requests, wait polls and four slot key payloads, withholding socket task service until all three transfers finish. It checks four Escape edges, four Backspace edges, an empty final report and a valid lighting slot on each socket.

With manual polling and a no-op waker the two bank releases occurred at 169 and 367 guest instructions. The eight keyboard IN writes occurred at 30,689, 41,884, 46,622, 51,233, 56,148, 60,880, 65,618 and 70,229 from the first DATA interrupt. These counts include the test loop and USB work. This replay uses a mock USB endpoint and does not measure physical host delivery or include an executor wake. Both builds repeated the same trace twice.

## Immediate rearming with async dispatch

At `9c7c5c2` the [board adapter](../keyboards/dygma/defy/neuron-wireless/src/spis.rs) releases each predictable reply in the SPIS interrupt. The default Embassy thread executor handles decoding, keyboard processing, lighting and USB. QEMU measured from the first interrupt instruction through TASKS_RELEASE with both sockets armed. Paired counts are cumulative from simultaneous arrival.

| Transfer | Stock single | Rust single, either port | Stock paired | Rust paired |
| --- | ---: | ---: | ---: | ---: |
| Steady READY poll | 310 | 189 | 310 / 663 | 189 / 427 |
| One key slot | 413 | 189 | 413 / 869 | 189 / 427 |
| Four key slots | 413 | 189 | 413 / 869 | 189 / 427 |

For paired full transfers the second release took 51% fewer guest instructions than stock and 79% fewer than the earlier Rust build. All three paired results held with 512 NOPs remaining in the foreground. Keeping the short reply copy inline reduced the paired count from 523 to 427. The interrupt executor experiment reached 189 / 433 and held the foreground until instruction 31,484 for paired full transfers. The default build resumed foreground execution after 458 instructions, before dispatch.

### Ownership and limits

* Embassy configures the peripherals and pins. Its handler masks END before the board handler runs. The board handler uses the nRF registers directly for DMA and waits for CPU semaphore ownership. At that revision it accepted at most one completion before the async task takes it via an Embassy signal.
* Each port has two static RX banks and one TX buffer. The ISR can publish a two byte reply and release the spare bank immediately. The task copies the previous bank, completes the ordinary controller transaction and enables END again. A second transfer may finish meanwhile. Its END stays latched until the task can handle it. A third arrival can still miss a rearm under sustained load.
* [Reply selection](../crates/dygma-protocol/src/spi.rs) allows write grants, valid DATA with a grant and an empty input batch, polls preserving a grant and unchanged connected READY polls. The async path handles reads, invalid frames, overflow, startup polls, saturation and uncertain state. Changes to display, USB session, reset state, keyscan settings and slot dispatch invalidate cached idle polls. After 500 ms of inactivity the ISR defers to the task to leave half the disconnect interval for handoff. This margin is an assumption. A prolonged stall across a disconnect could still lose acknowledged input.
* Two repetitions matched across all 39 timing cases. Both builds passed the [handoff replay](../keyboards/dygma/defy/neuron-wireless/examples/rearm/handoff.rs) on both ports, including delayed acquisition, a second END before consumption, a stale interrupt, all four slots, overflow, readback and the inactivity guard. The model explicitly pends an interrupt for a latched event. Confirm this behaviour on Nordic hardware. [Host tests](../crates/dygma-protocol/tests/spi.rs) compare immediate replies with ordinary link processing over 76,800 combinations of link state, command, length and clock count.
* These measurements cover the first release after an eligible completion. The fallback paths and the full cost to deliver HID reports remain separate. Next exercise three consecutive arrivals per socket during USB and lighting work, including invalidated READY polls and missed grants.

## Baseline before immediate rearming

At `10cbd0f` both Rust builds waited for the executor to release each socket. The following historical results use the same boundaries.

Counts start at the first SPIS handler instruction and include the store to TASKS_RELEASE. Each paired row gives cumulative counts for socket 1 then socket 2 from a single simultaneous arrival. Both sockets are armed even in the individual tests.

| Transfer | Active sockets | Stock | Rust thread | Rust interrupt |
| --- | --- | ---: | ---: | ---: |
| Status poll | 1 | 310 | 641 | 647 |
| Status poll | 2 | 310 | 718 | 724 |
| Status poll | Both | 310 / 663 | 724 / 1,237 | 730 / 1,243 |
| One key slot | 1 | 413 | 820 | 826 |
| One key slot | 2 | 413 | 897 | 903 |
| One key slot | Both | 413 / 869 | 903 / 1,595 | 909 / 1,601 |
| Four key slots | 1 | 413 | 1,042 | 1,048 |
| Four key slots | 2 | 413 | 1,119 | 1,125 |
| Four key slots | Both | 413 / 869 | 1,125 / 2,039 | 1,131 / 2,045 |

Stock swaps the input buffer pointers at `0x3278C`. The [Rust link](../crates/dygma-protocol/src/spi.rs) copies the received slots into a batch before releasing the DMA buffer. Three more slots cost 222 extra instructions per socket in Rust. [Bridge](../keyboards/dygma/defy/neuron-wireless/src/wired.rs) polls socket 1 first, so a lone socket 2 waits another 77 instructions. Both designs defer key decoding until after rearming.

Stock processes END, requests ACQUIRE, then handles ACQUIRED in a second interrupt. The table assumes immediate acquisition with the lower IRQ number winning ties. When both END handlers finish before either ACQUIRED interrupt, the first release moves to 593 for polls and 799 for either data size. The second stays at 663 and 869 respectively. These are two simulated event orders. Actual semaphore delays are unknown.

## Foreground work

The busy case leaves 512 NOPs plus four control instructions in the interrupted foreground path. The thread executor waits for this work. Stock and the P7 interrupt executor finish rearming before it resumes.

| Paired arrival | Stock busy | Thread busy | Interrupt busy | Foreground resumes with interrupt executor |
| --- | ---: | ---: | ---: | ---: |
| Status | 310 / 663 | 1,240 / 1,753 | 730 / 1,243 | 1,935 |
| One slot | 413 / 869 | 1,419 / 2,111 | 909 / 1,601 | 8,765 |
| Four slots | 413 / 869 | 1,641 / 2,555 | 1,131 / 2,045 | 28,442 |

With paired full transfers the interrupt executor saves 510 instructions to the second release under this load. It then spends another 26,397 instructions before returning to the foreground. P6 SPIS can interrupt P7, but the same executor must finish its current poll before servicing newly woken tasks. Higher priority USB interrupts can still run. Thread mode USB processing would wait. This experiment gives the interrupt task exclusive ownership of the bridge and events. Production shares those with USB and housekeeping through single context state.

## Reproduce offline

Run `cargo xtask rearm` from the repository root in the cached development shell with QEMU available. The [runner](../tools/xtask/src/rearm.rs) needs the pinned local HEX, cached Cargo dependencies and the ARM target. The recorded runs used Rust 1.100.1, QEMU 11.1.2, MPS2 AN386 and the release profile. All 39 cases repeated with identical counts.

* The [guest](../keyboards/dygma/defy/neuron-wireless/examples/rearm.rs) occupies a separate QEMU memory region above the Neuron flash. The runner verifies the HEX digest, converts it with objcopy and redirects only the two SPIS base addresses in a temporary binary at `0x3C05C` and `0x3C074`. It reconstructs the link, HAL and nrfx objects and runs the released buffer, mutex and listening routines. It skips board startup. No vendor code is committed.
* A private Cargo path override redirects SPIS, GPIO and RTC1 in nrf-pac under `target/rearm`. Both Rust builds use the [board adapter](../keyboards/dygma/defy/neuron-wireless/src/spis.rs), Embassy nRF driver, clock read and connected bridge with outbound traffic drained. One uses the raw thread poll with Embassy's SEV wake context. The other uses InterruptExecutor on EGU0_SWI0. They exclude the production USB and housekeeping futures. The thread count includes returning from the stimulus and entering the poll. It omits WFE.
* Before timing, both drivers expose READY with RX capacity 130. A poll clocks two FF bytes. Data follows a separate successful SEND_START grant. The same [frames](../keyboards/dygma/defy/neuron-wireless/examples/spis-replay/frames.rs) clock 34 or 130 bytes with alternating press and release slots. The guest writes directly to the armed RX pointers, sets DMA amounts and END, models automatic acquisition for Embassy and pends IRQ 4 and substitute IRQ 6 together for paired transfers. It checks END clear, RELEASE, RX capacity, TX length and READY or OK. Stock data must also reach the input buffer and set the callback flag.
* The [counter](../tools/qemu-trace/src/bin/rearm-count.rs) uses one guest instruction per translation block. It checks handler order, release count, the software interrupt and the guest success marker. Stock counts include both passes through `0x3C058` or `0x3C068` to the store at `0x3C020`, excluding the emulator glue outside the application. For Rust it identifies the release store at offset `0x28` immediately after clearing END at `0x104` on the same register base. The current counter also requires the last release before foreground execution resumes. The resume column counts to the first return to interrupted foreground code. For the thread build that happens before the executor poll.

These counts measure guest instruction paths. QEMU does not reproduce Nordic bus timing, exception cycle costs, EasyDMA arbitration, flash waits or the radio. The [earlier replay](spis-timing.md) uses different boundaries and mock transfers. Neither establishes a physical margin in microseconds.
