# SPI rearming during Focus table transfers

[Polling during housekeeping scans](#arrivals-during-housekeeping-scans) reduced the maximum observed socket two wait from 5,942 to 1,664 guest instructions for paired arrivals inside a scan. The [Superkey and combo replay](#active-superkeys-and-combos) adds 40 cases with timed holds and overlapping combos, bringing the total to 130. The [paired lighting replay](#paired-lighting-reads) adds 16 cases and isolates a Focus parser regression. The [Lens replay](#layer-lens-bursts) adds another 32 cases for 178 total.

On 18 December 2026 the largest observed delay to rearm socket two fell from **248,014 to 6,052 guest instructions** across the table cases. The longest wait moved from the first macro read packet to a macro write. The [ARM replay](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/qemu/replay-guests/examples/focus-replay.rs) compares firmware at `5c91450` and `7b5b7f7` with the same final replay source. Two runs for each revision gave identical counts. No keyboard was accessed.

See [matched Superkey uploads](#matched-superkey-uploads) and the [CDC receive comparison](cdc-receive.md) for the latest timing investigation. Earlier sections record the results at each revision.

## Results

Each cell gives the maximum for socket 1 / socket 2 across all executor turns for one request. Ready means CDC IN accepted every packet immediately. Paused means the first IN attempt returned pending once, including when that packet was the acknowledgement of a write.

| Operation | Original ready | Updated ready | Updated paused |
| --- | ---: | ---: | ---: |
| version read | 2476 / 2817 | 2338 / 2679 | 2225 / 2566 |
| macros write | 25744 / 26085 | 5711 / 6052 | 5573 / 5914 |
| macros read | 247673 / 248014 | 3691 / 4032 | 3661 / 4002 |
| keymap write | 7983 / 8324 | 5378 / 5719 | 5378 / 5719 |
| keymap read | 128535 / 128876 | 3633 / 3974 | 3603 / 3944 |
| colormap write | 21118 / 21459 | 5461 / 5802 | 5461 / 5802 |
| colormap read | 189044 / 189385 | 4273 / 4614 | 4243 / 4584 |
| superkeys write | 21204 / 21545 | 5372 / 5713 | 5372 / 5713 |
| superkeys read | 124470 / 124811 | 3630 / 3971 | 3600 / 3941 |
| theme write | 9055 / 9396 | 5320 / 5661 | 5320 / 5661 |
| theme read | 65370 / 65711 | 3634 / 3975 | 3604 / 3945 |
| combos write | 6215 / 6556 | 5328 / 5669 | 5328 / 5669 |
| combos read | 27942 / 28283 | 4766 / 5107 | 4736 / 5077 |
| palette write | 6317 / 6658 | 5446 / 5787 | 5446 / 5787 |
| palette read | 9302 / 9643 | 3512 / 3853 | 3482 / 3823 |
| populated write | 15259 / 15600 | 5520 / 5861 | 5382 / 5723 |
| populated read | 31030 / 31371 | 4270 / 4611 | 4240 / 4581 |

The control is `hardware.version`. Synthetic uploads use 2,048 macro bytes at 255, 800 custom keys at 65,535, 1,780 colour indices at 15, 774 Superkey words at 65,534, 534 theme and 64 palette bytes at 255 and 289 zero combo fields. The populated case repeats one enabled six position combo in all 32 slots to exercise membership construction. The inputs stress the parser and table sizes. They are unsuitable for restoring to a keyboard.

## What changed

* The [Focus parser](../../crates/keyboard-settings/src/lib.rs) formats enough numeric fields for each CDC packet on demand. A number spanning a packet boundary is formatted once. The synchronous client still receives a complete frame. The 8,197 byte macro response still takes 129 IN packets. Its first ready packet took 4,032 instructions to rearm socket two, down from 248,014. Later packets cost up to 3,066, up from 1,044. The work is distributed across the response.
* Byte tables are range checked and packed during receipt. Only a valid complete line changes settings. The [CDC task](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/crates/usb-composite/src/cdc.rs) yields before processing a bulk terminator following other bytes in the same processing step and again before acknowledging the parsed edit. A bulk line has at least 32 completed arguments. The original measurements here predate the 32 byte input budget. USB reset can interrupt an acknowledgement after a completed edit. Always check readback.
* Role timings and the Superkey map update independently. [Combo loading](../../crates/keyboard-engine/src/chords.rs) detects repeated positions while building the membership bits and removes any partial membership for invalid records.
* The [host tests](../../firmware/dygma/defy/neuron-wireless/tests/usb/sockets/tables.rs) compare all seven writable tables byte for byte, check a zero length terminating packet, reject invalid final fields, interrupt uploads and readback, and interleave Ctrl+P transitions across both sockets with blocked CDC and HID.

## Measurement limits

The replay establishes two wired peers and starts the real Embassy USB and bridge futures. Each measured turn begins at the injection marker, pends TWISPI1 and GPIOTE, polls USB once and polls the bridge once. IRQ 6 substitutes for SPI2 as in the [configuration replay](../spis-timing.md). The sockets complete two byte idle polls. Rearming is the start of the next simulated exchange. Counts include injection and mock driver overhead. There were 1,715 paired completions before and 1,747 after, each with both interrupt entries and both rearm markers. The trace counts execution records only.

These are Cortex M4 guest instructions. No conversion to nRF52833 cycles, real time or guaranteed timing margin is established. The original 34 cases exclude simultaneous matrix processing, real DMA and bus arbitration, and sustained stalls. The [default image](../memory.md#focus-candidate) now occupies 15 flash pages. Confirm recovery and the supported erase range before any hardware trial.

## Dense typing and macro playback

At `2d8270b` the [typing replay](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/qemu/replay-guests/examples/focus-replay/typing.rs) measured **12,508 / 13,118 guest instructions** to rearm sockets 1 and 2 during a colour map write. Socket 2 waited 89% longer than with identical SPI traffic, empty matrices and no playback. Two complete runs matched across 4,291 paired completions, including 2,544 in these 32 new cases. The instrumented mock moved the original idle maximum to 6,074. Use the empty matrix control below for comparisons.

| Workload | Maximum through housekeeping | Colour map write | Colour map read | Superkeys write | Superkeys read |
| --- | ---: | ---: | ---: | ---: | ---: |
| Empty | 593 | 6244 / 6934 | 4897 / 5284 | 6062 / 6752 | 4478 / 5168 |
| Macro only | 2828 | 9230 / 9920 | 7729 / 8116 | 9048 / 9738 | 7320 / 8010 |
| Dense only | 596 | 7001 / 7611 | 5447 / 5834 | 6819 / 7429 | 4478 / 5168 |
| Dense and macro | 6106 | 12508 / 13118 | 10822 / 11209 | 12326 / 12936 | 9590 / 10200 |

Each operation shows the maximum per socket across both tick phases. The housekeeping column measures injection through the end of `Bridge::tick`, including both interrupt handlers. These are independent maxima. In the combined workload socket 2 peaked at 12,595 with ticks on the two byte request and 13,118 with ticks on the 34 byte data frame. On colour map reads the request phase was slower at 11,209 against 10,904.

* Each scenario starts with two connected halves and a synthetic custom layout mapping all 80 positions to usages 4 through 83. Both sockets complete immediately after the preceding bridge poll. A simulated millisecond passes every second turn. When due, housekeeping runs before USB, followed by the next bridge poll. Both sockets rearm before dispatching the received key slots. This timing excludes arrivals partway through dispatch.
* Both halves alternate a send request and one key frame. Dense cases alternate 40 and 80 held positions every second frame. Repeating the intervening frame leaves time to send both physical reports and the macro changes. CDC and HID accept output immediately. The colour map takes 86 write and 84 read turns, Superkeys takes 75 and 73. Playback starts before timing and continues across all four requests. The replay checks 159 transitions of usage 100, counts physical reports and verifies the final release on tick 160 and an empty keyboard report after releasing both halves.
* The separate [host regression](../../firmware/dygma/defy/neuron-wireless/tests/usb/sockets/tables.rs) compares 510 complete keyboard reports, including alternating all 80 positions during a colour map transfer with limited readback and replacing a macro while its key is held. The final macro upload packet releases the macro key and preserves the physical keys.
* The increase through housekeeping is consistent with the synchronous held key scan when playback changes. This replay excludes macro start, sustained endpoint blocking and role or combo actions. It cannot establish a physical time margin. These figures predate the scheduling change.

## Servicing both sockets before USB

At `0acd407`, [main](../../firmware/dygma/defy/neuron-wireless/src/main.rs) polls the [bridge](../../firmware/dygma/defy/neuron-wireless/src/bridge.rs) and then USB. The bridge retains the existing bounded slot dispatch, polls housekeeping and gives the same two pinned socket futures one further poll, even when the timer is pending. A completion prepares the wire reply and wakes the executor. Its flag stays set until the next dispatch turn. This keeps a second batch of key processing out of the path to USB.

The [replay at 54a811e](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/qemu/replay-guests/examples/focus-replay/typing.rs) produced identical counts twice across 4,927 paired completions. Maxima below cover both tick phases and all four requests. The baseline is `2d8270b`. Each pair gives socket 1 / socket 2 in Cortex M4 guest instructions.

| Workload at housekeeping entry | Before | After |
| --- | ---: | ---: |
| Empty key frames | 6244 / 6934 | 1184 / 1874 |
| Macro only | 9230 / 9920 | 3419 / 4109 |
| Dense only | 7001 / 7611 | 1264 / 1877 |
| Dense and macro | 12508 / 13118 | 6777 / 7387 |

The combined maximum fell 46% for socket 1 and 44% for socket 2. The maximum through housekeeping remained 6,106. With a tick on the grant the combined pair reached 6,474 / 6,861. With a tick on the key frame it reached 6,777 / 7,387. The same peaks now apply across both tables and directions. USB processing occurs after both rearm markers.

Eight additional cases inject immediately **after** the new poll with both workloads active. The measurement starts before USB and ends during the next bridge poll. The next tick falls outside this interval. The worst pair was 6,519 / 7,129 on a colour map write. All 66 existing cases retained their poll counts, first IN turn and packet counts. The original 34 cases exercise the standalone bridge with no housekeeping and peaked at 6,077 for socket two.

The [host test](../../firmware/dygma/defy/neuron-wireless/tests/usb/sockets/tables.rs) checks both replies and the executor wake before each of 84 CDC packets. It checks exact physical reports on subsequent turns, 21 macro taps, final releases and no idle wake. The replay verifies ordering and progress in polls. It cannot establish USB latency in time, an nRF timing margin or the effect of arrivals partway through a synchronous housekeeping scan. The next section isolates those arrivals.

## Arrivals during housekeeping scans

At `2b1837f` the [bridge](../../firmware/dygma/defy/neuron-wireless/src/bridge.rs) snapshots rows and releases the mutable controller borrow before the scan. The existing keyboard callback polls the same pinned socket futures every eight processed positions until both sockets have completed. The current scan keeps its snapshot. Only link processing and rearming occur in the callback. The final poll before USB still covers short or skipped scans, and the executor wake preserves deferred slot dispatch. [Main](../../firmware/dygma/defy/neuron-wireless/src/main.rs) polls a one millisecond Embassy timer with the executor waker, runs the first tick immediately and schedules the next delay after each tick.

The [ARM replay](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/qemu/replay-guests/examples/focus-replay/typing.rs) runs the same dense macro workload twice per tick phase. Cases 75 through 82 defer service until after the scan. Cases 83 through 90 enable it. Both modes inject both interrupts immediately after a selected checkpoint, forcing a wait until at least the next checkpoint. Each pair below lists maximum guest instructions to rearm socket 1 / socket 2. The final columns measure the wait from the same injection to the USB poll.

| Arrival after processed positions (40 / 80 held) | Pairs per mode | Deferred | Serviced | USB deferred | USB serviced |
| --- | ---: | ---: | ---: | ---: | ---: |
| Early, 8 / 8 | 106 | 5332 / 5942 | 1054 / 1664 | 6002 | 6317 |
| Middle, 24 / 40 | 106 | 3956 / 4566 | 1054 / 1664 | 4626 | 4841 |
| Before final checkpoint, 32 / 72 | 104 | 2580 / 3202 | 1054 / 1664 | 3262 | 3377 |

* The longest measured waits inside a scan fell 80% for socket 1 and 72% for socket 2. The maximum wait to start the USB poll increased by 315 instructions for early arrivals, 215 for middle arrivals and 115 for the final group. These differences include the replay callback and mock socket overhead.
* Two runs matched across 6,199 paired completions. Each mode includes 316 pairs injected inside a scan. The first tick has no keys held and turns without a tick inject at entry. These turns count towards per request maxima but are excluded from the table. The analyser checks that the two rearms occur before the end of the scan only in the serviced comparison and that both precede USB.
* For arrivals at housekeeping entry with dense typing and playback, the maxima fell from 6,777 / 7,387 to 3,501 / 4,111. Arrivals after the final poll still reached 6,518 / 7,128 during a colour map write. These waits include the USB poll. All 74 prior cases retained their poll counts, first IN turn and packet counts.
* The [host test](../../firmware/dygma/defy/neuron-wireless/tests/usb/sockets/tables.rs) injects release frames during 21 scans with 80 held keys. It checks either socket leading at checkpoints 2 and 8, or both together at checkpoint 5, across 84 colour map packets. It verifies immediate rearming, exact HID reports, deferred wake and idle behaviour. Staggered arrivals here are functional checks. The ARM timing table measures simultaneous completions.
* These scan tests exclude active roles and combos, actual EasyDMA timing and interrupt latency on the Neuron. The eight position interval provides no time guarantee. No device was accessed.

## Active Superkeys and combos

The [binding workload](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/qemu/replay-guests/examples/focus-replay/bindings.rs) compares the same three physical positions with ordinary keys, a Superkey, a combo and both features enabled. Each scenario writes and reads 1,780 colour indices and 2,048 macro bytes over CDC. These transfers leave the active keymap, Superkeys and combos intact. Macro playback is off.

* The replay holds position 0, adds positions 1 and 15 from opposite halves, releases the pair, then releases position 0. Each cycle takes 14 key frames and 14 send requests per socket. A simulated millisecond passes every two turns. The current scenario runs 23 cycles over 644 turns.
* Superkey 53980 has tap usage 104 and hold usage 100. The hold starts after the 2 ms threshold. Combo positions 1 and 15 produce usage 101. A competing combo adds position 2 for usage 103, so the shorter match waits for the 5 ms window. At `ace192f` the strict expiry check resolves it at 6 ms. The ARM assertions and analyser sample turns 20 and 21 instead of 18 and 19. The idle requirement is zero. Ordinary keys use usage 100 for position 0 and 102 for both combo members.
* At `5be4ffb` the [modifier mask replay](../spis-timing.md#modifier-mask-replay) checks six reports per cycle without a combo. The duplicate usage 102 appears on turn 10, releases on turn 11 and returns on turn 12. A combo consumes the pair and keeps the four report sequence.
* The mock verifies the exact 30 byte keyboard report and executor turn for each transition. With both enabled, the expected usages are 100, then 100 and 101 together, then 100, then none. The hold and combo resolve on separate ticks while the Superkey stays held across the combo. Ticks alternate between the grant and data phases across runs. Late runs inject after the last socket poll before USB, so USB sees the tick output on the following turn.
* The [host test](../../firmware/dygma/defy/neuron-wireless/tests/usb/sockets/tables.rs) separately checks 42 cycles with an immediate combo and a zero hold threshold. Each half leads in turn. It compares 168 exact keyboard reports and the full colour readback, limiting CDC IN to one packet at a time.

At `ce00a1f` two runs matched across 10,499 paired SPI completions, including 4,300 in the binding cases. The 90 earlier cases retained their poll counts, first IN turns and packet counts. The mock now copies each keyboard report for checking. Compare delays within the same build because this extra work affects USB timing.

Each cell shows maximum guest instructions from paired injection at housekeeping entry to socket 1 / socket 2 rearming. The comparison uses the same decision turns in each workload, including the ordinary key control. Each decision column covers 30 pairs per row across both tick phases.

| Workload | Hold decision turn | Combo decision turn | All turns |
| --- | ---: | ---: | ---: |
| Ordinary keys | 1266 / 1876 | 1186 / 1876 | 1266 / 1876 |
| Superkey only | 3776 / 4386 | 1186 / 1876 | 3776 / 4386 |
| Combo only | 1266 / 1876 | 3456 / 4146 | 3456 / 4146 |
| Both | 3867 / 4477 | 3456 / 4146 | 3867 / 4477 |

With both enabled the hold decision took up to 3,197 instructions through housekeeping and 4,537 to the USB poll. The combo decision took up to 4,206 to USB. Both sockets rearmed before USB on these turns. Fewer than eight positions were active, so these scans relied on the final poll after housekeeping.

When both completions arrived **after** that poll, the largest waits were 6,704 / 7,320 on a macro write, 4,027 / 4,668 on a macro read, 6,587 / 7,203 on a colour write and 4,493 / 5,109 on a colour read. These intervals include USB processing. All ten runs of the four request sequence took 86, 84, 131 and 129 turns respectively in write then read order for colours then macros. The replay checked 600 keyboard reports per run of the suite. It does not cover replacing active bindings, simultaneous decision deadlines or real hardware timing.

At `ace192f` all 178 Focus cases retained their CDC poll counts, first IN turns and packet counts from `c116ae4`. This functional run used `one-insn-per-tb=off` and cannot measure instruction delays. The separate [SPIS replay](../spis-timing.md) used one instruction per block and passed all 93 cases. Its maximum staggered delay rose from 5,768 to 6,117 guest instructions in case 48. See the subsequent [case 48 investigation](../spis-timing.md#staggered-case-48).

## Reproduce offline

Use Bash, QEMU and LLVM as in the [existing instruction replay](../spis-timing.md#repeat-the-instruction-count). Keep the replay ELF off physical hardware. The [Rust analyser](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/tools/neuron-inspect/examples/focus-trace.rs) streams the trace and rejects missing or misordered markers, incomplete cases and a missing success marker.

```sh
set -eo pipefail
cargo build --locked --release -p neuron-inspect --example focus-trace
cargo build --locked --release --target thumbv7em-none-eabihf \
  -p dygma-neuron-wireless --features device --example focus-replay
elf=target/thumbv7em-none-eabihf/release/examples/focus-replay
mkdir -p target/tables
llvm-objcopy -O binary --only-section=.vector_table "$elf" target/tables/vectors.bin
timeout 300s qemu-system-arm -machine mps2-an386 -kernel "$elf" -nographic -monitor none -serial none -nic none -no-reboot \
  -device loader,file=target/tables/vectors.bin,addr=0,force-raw=on \
  -accel tcg,one-insn-per-tb=on -d exec,nochain -D /dev/stdout | target/release/examples/focus-trace
```

Cases 1 through 15 are ready. Cases 16 through 30 repeat with a pause. Cases 31 through 34 cover populated combos in both modes. The output gives poll count, first IN poll, IN packet count, maximum wait per socket and maximum wait for socket two after the first IN packet. Cases 35 through 66 alternate the tick phase for each workload, with four requests per phase. Cases 67 through 74 inject just before USB. The analyser checks that the USB marker follows both rearms in cases 35 through 66 and precedes them in the late cases. Cases 75 through 90 also print scan statistics on stderr. The last column on stdout measures injection to the end of housekeeping when marked, including any intervening socket polls. Late and idle cases omit the marker and report zero. Cases 91 through 122 inject at housekeeping entry. The analyser reports the two decision turns per cycle on stderr for each workload. Cases 123 through 130 inject just before USB with both bindings enabled. For the historical idle comparison use the replay, mock and analyser from `69939ce` with both firmware revisions. Keep the same Rust toolchain, target settings and emulator.

## Wired lighting build

The first 130 cases exercise the bridge with [wired lighting](../lighting-stock.md#asynchronous-wired-delivery) enabled at `1dd3efb`. The 10,499 paired completions include key traffic while uploading colour maps. These cases do not measure simultaneous lighting read requests. The separate [host tests](../../firmware/dygma/defy/neuron-wireless/tests/usb/sockets/lighting_wired.rs) check the contents of those replies.

| Socket two wait in guest instructions | Previous binding replay | Wired lighting build |
| --- | ---: | ---: |
| Serviced early scan arrival | 1,664 | 1,775 |
| Combined hold decision | 4,477 | 4,618 |
| Combined chord resolution | 4,146 | 4,287 |
| Late grant during macro write, case 125 | 7,320 | 8,845 |

The largest increase in this table occurs during a macro write. The profile below separates this regression from lighting slot preparation.

## Paired lighting reads

The [ARM replay](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/qemu/replay-guests/examples/focus-replay/lighting.rs) at `3c504fa` reproduces the previous 130 results exactly. At `f18a493`, the [parser](../../crates/keyboard-settings/src/lib.rs) keeps byte handling small and calls `finish_line` only at a text newline. Binary discard still runs first. The half protocol and USB scheduling are unchanged.

### Where the regression came from

In case 125, poll 18, a 64 byte macro upload packet with 48 digits and 16 spaces overlaps two incoming key frames. Grouping guest instructions by symbol from injection up to the second rearm gave the following results.

| Replay build | USB poll and separately emitted push_stream | memcpy | Line::separate | Total wait |
| --- | ---: | ---: | ---: | ---: |
| `ce00a1f` | 4,465 | 1,301 | 400 | 7,320 |
| `6dbf7de` | 1,847 + 4,032 | 1,301 | 400 | 8,845 |

The USB and parser symbols account for 1,414 of the additional 1,525 instructions. The older replay inlined `push_stream`. The lighting replay called it once per byte, including the function setup for command completion. Neither half requested lighting in this window. To repeat this comparison, build each historical replay with its matching sources. Use the current analyser with `--profile 125 18` appended to the last command in [Reproduce offline](#reproduce-offline). Both numbers start at one. Profile mode reports one window and requires both rearms. Run the normal analyser separately for whole suite validation.

Check the default production ELF with `llvm-objdump --demangle -d`. Both original production builds already called `push_stream` at addresses `0x3064A` and `0x30660` respectively. The compiler changed its decision in the replay. The new default image calls `finish_line` at `0x306B8` with no separate per-byte call. The observed regression cannot be extrapolated to the physical device.

### Results with stock half reads

Cases 131 to 138 service both sockets before USB. Cases 139 to 146 inject immediately before USB and rearm afterwards. Each group of four runs a full colour map write and read, then a full macro write and read. Cases 135 to 138 and 143 to 146 force eight consecutive pending CDC IN attempts per request. Each simulated half polls, requests a slot, clocks the 34 byte response and requests a new transfer with command 28 after the queue empties. Both halves use uniform synthetic colours so their replies must match. Validation runs outside the timing window.

Each cell shows the maximum wait to rearm socket 1 / socket 2 in guest instructions. The late rows cover paired read grants, including building the two outgoing packets.

| Activity | Before at `3c504fa` | After at `f18a493` |
| --- | ---: | ---: |
| Original case 125, macro upload with key frames | 8174 / 8845 | 6605 / 7276 |
| Early lighting grants | 1950 / 3866 | 1950 / 3866 |
| Early full slot completions | 598 / 1162 | 598 / 1162 |
| Late colour upload, ready or paused | 8283 / 10199 | 6725 / 8641 |
| Late macro upload, ready or paused | 8401 / 10317 | 6833 / 8749 |
| Late colour readback, ready | 4709 / 6625 | 4710 / 6626 |
| Late colour readback, paused | 4826 / 6742 | 4827 / 6743 |
| Late macro readback, ready | 5572 / 7488 | 5328 / 7244 |
| Late macro readback, paused | 5130 / 6627 | 4886 / 6383 |

The late macro upload peak fell by 1,568 instructions. Early grants still cost more than clocking an already prepared reply. During case 141, the peak for full slot completions fell from 7,613 to 6,045 on socket two. An experimental numeric continuation loop reduced case 125 further to 6,521 but raised the paired macro upload peak to 9,129. The simpler split gave the lower worst case.

Each build matched across two runs of 146 cases and 12,283 paired completions. The 1,784 additional pairs comprise 562 grants, 560 full slot reads and 662 other transactions. Each paused group ends with a reply armed. The analyser reports these phases separately on stderr. Poll counts, first IN turns and packet counts match across builds. The [host test](../../firmware/dygma/defy/neuron-wireless/tests/usb/sockets/lighting_wired.rs) additionally checks distinct hand mappings in both socket orders, full readback bytes, CRC, retries and progress with CDC blocked.

The lighting cases keep the clock fixed and drive both sockets in lockstep. They exclude staggered requests, simultaneous typing on one socket while the other reads lighting, real DMA latency and physical rendering. No timing margin is established.

## Automatic Lens build

At `bb347a6` both ARM replays check the initial [Lens layer report](lighting-hid.md#rust-usb-delivery) separately from the four ordinary release reports. Two Focus runs matched across 146 cases and 12,283 paired completions. Poll counts, first IN turns and packet counts matched `f18a493`. The socket two peak fell from 7,276 to 7,056 guest instructions in case 125 and rose from 8,749 to 8,783 in cases 141 and 145. The standalone 93 SPI cases also matched twice. Their largest staggered wait was 5,517. These measurements cover the updated firmware with the initial notification drained. Lens bursts during the measured interval still need profiling.

## Legacy lighting build

At `997bf51` the [legacy theme](../lighting-stock.md#partial-edits-and-legacy-aliases) streams 178 RGB triples with the stock aliases. Index 175 reads black. The all 255 upload therefore produces a 2,135 byte response including the terminator, six bytes shorter than before. It still occupies 34 packets. The maximum wait on socket two for a ready theme read rose from 4,151 to 4,484 guest instructions and the write rose from 5,586 to 5,588.

Both runs matched across 146 cases and 12,283 paired completions. Poll counts, first IN turns and IN packet counts matched `bb347a6`. Case 125 reached 7,058 guest instructions on socket two and cases 141 and 145 peaked at 8,785. The 93 standalone scenarios matched twice, with the largest staggered wait at 5,519. These are simulated counts for full transfers. The USB tests separately check partial writes, reset and both socket orders.

## Effect selection build

The first [effect selection](../lighting-stock.md#effect-selection) build at `44591ff` increased the peak delay on socket two during concurrent lighting reads and macro uploads. At `7ff05d5` numeric bytes bypass the effect parser and the compiler inlines number accumulation and field separation. The table gives guest instruction counts for socket two.

| Case | Before (`997bf51`) | First (`44591ff`) | Revised (`7ff05d5`) |
| --- | ---: | ---: | ---: |
| 4 keymap write | 5,646 | 6,186 | 5,623 |
| 10 theme write | 5,588 | 6,110 | 5,517 |
| 11 theme read | 4,484 | 4,588 | 4,588 |
| 125 macro upload with incoming keys | 7,058 | 7,578 | 6,986 |
| 141 and 145 macro upload with lighting reads | 8,785 | 9,307 | 8,714 |

Both builds matched their respective repeats across 146 cases and 12,283 paired completions. Poll counts, first IN turns and packet counts matched the previous build. Some reads still cost more, with the largest increase of 147 instructions in case 16. The revised standalone bridge matched twice across 93 cases and peaked at 5,521 for staggered arrivals. These runs exercise existing table traffic. Host USB tests cover the new effect arguments separately. Hardware timing remains unknown.

## Layer Lens bursts

The [ARM workload](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/qemu/replay-guests/examples/focus-replay/lens.rs) at `c4d32ba` runs the same four requests for each condition. Cases 147 to 162 poll both sockets before USB. Cases 163 to 178 poll USB first to model completions just after the last socket poll. Each group uploads then reads 1,780 colour indices and repeats with 2,048 macro bytes. The CDC endpoint stays ready. Each measured turn completes a pair of SPI grants or a pair of key frames. The grant and data phases continue across request boundaries.

Each hand alternates six presses and releases over the first twelve data pairs of every request. The control maps both positions to zero. The other cases use simple hold on the left and a momentary layer on the right. The replay checks the initial layer separately, then checks every report including padding. The expected sequence is hold, layer 1, release, layer 0. The USB writer yields after each report.

* Ready HID delivers 24 reports in consecutive turns, starting on the first data turn when sockets run first or one turn later when USB runs first.
* Blocking HID for the first 12 turns delivers all 24 in turns 13 to 36.
* Blocking HID for 36 turns delivers nine in turns 37 to 45. The outstanding write survives. The next 17 events exceed the 16 slot queue and collapse into the last two events by type. Six later events follow. Both final releases survive. The [staggered host tests](lighting-hid.md#bursts-during-colour-transfers) cover a third type.

Use the [offline commands](#reproduce-offline). On stderr, `sent` counts turns accepting a Lens report and `other` covers the rest, including blocked writes. `first`, `last` and `peak_poll` count from one within each request. `through_turn` measures injection to the completion of both socket and USB polls. This includes key dispatch after rearming, queue compaction and mock endpoint work. The marker precedes report verification. A long turn can delay a subsequent arrival even if both current transfers have already rearmed.

| Poll order | HID | Socket 1 max | Socket 2 max | Full turn max |
| --- | --- | ---: | ---: | ---: |
| Sockets first | Control | 773 | 1,513 | 11,098 |
| Sockets first | Ready | 773 | 1,513 | 11,994 |
| Sockets first | Block 12 turns | 773 | 1,513 | 11,985 |
| Sockets first | Block 36 turns | 773 | 1,513 | 14,357 |
| USB first | Control | 5,894 | 6,347 | 11,098 |
| USB first | Ready | 6,414 | 7,154 | 11,985 |
| USB first | Block 12 turns | 6,414 | 7,154 | 11,985 |
| USB first | Block 36 turns | 6,343 | 7,003 | 14,357 |

Each column gives an independent maximum in guest instructions over four requests. With USB first, the second socket waited up to 807 more instructions with ready HID than in the control. The maximum occurred during a colour upload. Macro uploads rose from 6,314 to 7,053 on socket two. The comparison includes the physical actions, layer handling and mock report copy. It does not isolate the USB writer. With sockets first, both waits stayed constant. The longest full turns occurred on poll 18 of cases 159 and 175, when the queue compacted during a colour upload. Both sockets had already rearmed. The [staggered replay](#staggered-arrivals-during-lens-compaction) measures a second completion inside that work.

Both runs matched across 178 cases and 15,723 paired completions. The 32 new cases contributed 3,440 pairs and 456 accepted Lens reports excluding initial state. All eight groups took 86, 84, 131 and 129 turns respectively. The earlier 146 cases retained their poll counts, first IN turns and packet counts. Case 125 reached 6,988 and the overall socket two peak stayed at 8,714 in cases 141 and 145. The 93 standalone cases also matched twice. The largest staggered wait remained 5,521. The device image hash matched `7ff05d5`.

The Lens replay uses a fixed clock, paired incoming keys and no other HID traffic after setup. It does not drain outgoing lighting packets, model real DMA or measure elapsed time. The [mixed replay](#staggered-keys-and-lighting-reads) covers incoming key frames alongside outgoing lighting reads.

## Staggered arrivals during Lens compaction

At `cb164a6` the [dedicated ARM example](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/qemu/replay-guests/examples/lens-replay.rs) interrupts the real queue code with a simulated completion from the other socket. **Compaction delayed the second socket even though its interrupt ran.** The [bridge](../../firmware/dygma/defy/neuron-wireless/src/bridge.rs) rearms the leading socket before dispatching its key slot. This sparse scan has no socket service point inside [Lens enqueue](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/crates/usb-composite/src/lens.rs). The delayed completion flag waits until control returns to the bridge. Both sockets rearmed before the next USB poll in every measured window.

The table gives guest instructions from interrupt entry to the start of the next mock exchange for that socket. Each row repeated exactly across full colour map and macro uploads and readbacks. Two complete runs produced identical output for all 32 cases.

| Leading socket | Leading wait | Delayed socket | Control | Early | Middle | Late |
| --- | ---: | --- | ---: | ---: | ---: | ---: |
| 1 | 745 | 2 | 964 | 4,229 | 3,228 | 2,228 |
| 2 | 792 | 1 | 1,125 | 4,362 | 3,361 | 2,361 |

Only the control and early cases use the same timer delay. Compared with the control, early arrivals waited an extra 3,265 instructions on socket two and 3,237 on socket one. The middle and late cases interrupt progressively less remaining work. The difference between directions includes dispatch order and the different key actions. The longest wait is a sample, not a bound.

### Workload and checks

* The left hand generates a simple hold and a simple tap. The right hand activates layer 1 momentarily. Eight paired key frames generate 17 events. In the compaction cases, one report is blocked in the writer and 16 are queued. The leading key frame on turn 18 triggers compaction. In the control, HID accepted six reports before blocking, leaving room to enqueue the same action.
* Both sides have a send grant before the measured data frames. The leading completion uses TWISPI1 or GPIOTE. SysTick sets the other completion flag without adding instrumentation inside the firmware. In the original replay at `cb164a6`, reloads 600, 800 and 1,000 place the delayed interrupt in successive thirds of the enqueue span under the QEMU settings below. At reload 600 the control has already finished its ordinary enqueue. The [trace analyser](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/tools/neuron-inspect/examples/lens-trace.rs) rejects an unexpected interrupt phase, wrong arm order, USB before rearming or a missing final success marker.
* The example checks the next two byte response after each data frame, every delivered 64 byte Lens report and the final releases. Each control delivers all 22 events. Compaction delivers eight, including the outstanding write and the latest event per type. When socket two leads, its layer release also arrives first on the next paired dispatch. An extra idle key frame on socket two restores dispatch order between requests.
* Colour write, colour read, macro write and macro read still finish in 86, 84, 131 and 129 turns. The example checks CDC lengths and completion. The separate [host tests](lighting-hid.md#bursts-during-colour-transfers) verify colour contents. The clock supplied to the bridge stays fixed. This replay covers incoming keys with CDC traffic. It omits outbound lighting reads, real IRQ latency, DMA and physical CS spacing. The mock timer handler contributes to the delayed wait. No conversion to hardware time is justified.

### Repeat the staggered Lens replay

Use the development shell with QEMU and GNU objcopy available. Keep this example in QEMU. Use `lens-trace --calibrate` in place of the final analyser to inspect offsets after a compiler change. Calibration prints partial windows and does not validate a run. Repeat with the strict analyser before recording results.

```sh
set -eo pipefail
cargo build --locked --release -p neuron-inspect --example lens-trace
cargo build --locked --release --target thumbv7em-none-eabihf \
  -p dygma-neuron-wireless --features device --example lens-replay
elf=target/thumbv7em-none-eabihf/release/examples/lens-replay
mkdir -p target/tables
objcopy -I elf32-little -O binary --only-section=.vector_table "$elf" target/tables/lens.bin
timeout 300s qemu-system-arm -machine mps2-an386 -kernel "$elf" -nographic -monitor none -serial none -nic none -no-reboot \
  -device loader,file=target/tables/lens.bin,addr=0,force-raw=on \
  -icount shift=3,align=off,sleep=off -accel tcg,one-insn-per-tb=on \
  -d exec,nochain -D /dev/stdout | target/release/examples/lens-trace
```

The output columns `usb`, `first`, `tick` and `last` are offsets from the begin marker to the USB marker, the first direct enqueue instruction, SysTick entry and the last direct enqueue instruction before the second arm. The span includes nested calls. The `before` and `after` columns count only instructions attributed directly to enqueue on either side of SysTick.

## In place Lens compaction

At `b3dda76` the [queue](lighting-hid.md#rust-usb-delivery) keeps only the newest event per group in one reverse scan when full. Both directions showed about **57% fewer guest instructions before rearming the delayed socket** at matched early arrivals. The leading socket still took 745 instructions on socket one and 792 on socket two.

| Delayed socket | Previous control | Updated control | Previous early | Updated early | Updated middle | Updated late |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 1,425 | 1,419 | 4,662 | 1,971 | 1,771 | 1,571 |
| 2 | 1,464 | 1,458 | 4,729 | 2,013 | 1,813 | 1,613 |

The extra wait over the same build's control fell from 3,237 to 552 instructions on socket one and from 3,265 to 555 on socket two. The timer still interrupts the queue work and the bridge still rearms after the scan. These are simulated counts for this workload. They do not establish a physical timing margin.

The previous timer offsets would now miss the shorter compaction window. Use the [staggered commands](#repeat-the-staggered-lens-replay) with the revised example. With socket one leading, the new reloads are 500, 540 and 580. With socket two leading they are 540, 580 and 620. Each control uses the first reload. To reproduce the comparison use `21fd159` with the same control and early reloads as the revised example, retaining 800 and 1,000 for the previous middle and late cases. This explains the different early counts from the original 600 reload. Only compare control and early across builds.

Each build matched twice across 32 cases. Colour and macro transfers retained their original lengths and turn counts. Each control delivered 22 events and each overflow delivered the same eight reports in order, including the pending write, final layer and releases.

Across the 178 Focus cases in the revised build, both runs matched over 15,723 paired completions. CDC poll counts, first IN turns, packet counts and Lens delivery counts and turns matched `c4d32ba`. The longest overflow turn in the paired Lens cases fell from 14,357 to 11,699 instructions. The peak with ready HID was 11,979. The largest Lens wait on socket two fell from 7,154 to 7,146. The separate lighting read peak during macro uploads rose from 8,714 to 8,718. Both runs of the 93 standalone scenarios matched with a staggered peak of 5,522, up one instruction.

## Staggered keys and lighting reads

**A key frame that missed the final socket poll waited through USB processing.** In the [ARM replay](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/qemu/replay-guests/examples/mixed-replay.rs) at `70de0b0`, the peak for an actual key frame was 5,653 guest instructions. Of those, 4,854 fell between the USB poll markers. This happened during a macro upload with keys on socket two. Turn 84 overlapped a lighting grant and turn 124 overlapped a lighting data read. The waits were identical even though preparing a lighting packet took more work than completing a read.

The table gives independent maxima from interrupt entry to mock rearm. Only turns containing an actual command 10 key frame are included. A grant is the reader's `02 02` request to build a lighting packet. Data is the subsequent 34 byte exchange. The final column covers the lighting socket during either overlap.

| Keys on socket | Key completion | Key wait with grant | Key wait with data | Lighting wait |
| --- | --- | ---: | ---: | ---: |
| 1 | Paired | 742 | 741 | 2,859 |
| 1 | During lighting | 2,569 | 1,607 | 2,001 |
| 1 | Before USB | 5,607 | 5,607 | 1,963 |
| 1 | During USB | 5,439 | 5,439 | 1,962 |
| 2 | Paired | 2,971 | 1,408 | 1,934 |
| 2 | During lighting | 2,120 | 1,158 | 1,955 |
| 2 | Before USB | 5,653 | 5,653 | 1,916 |
| 2 | During USB | 5,485 | 5,485 | 1,916 |

The largest wait across **all** key socket transactions was 6,158 instructions. That was a confirmation poll in case 27, turn 20, following the key frame on turn 19. The USB poll included the previous keyboard report and occupied 5,668 instructions. The lighting socket had already rearmed. The [follow up](#bounded-cdc-input) retains the final socket check before USB.

### What the replay covers

Each combination of socket assignment and arrival schedule runs a full colour map upload and readback followed by a macro upload and readback. At `70de0b0` the four requests took 86, 84, 131 and 129 turns. The two half state machines continue across request boundaries. Every five turns the typing half polls, requests a send grant, waits, sends a key frame and confirms. The opposite half polls for lighting, requests and reads packets, then asks for a refresh with command 28 after draining the queue. The mock checks the reply actually armed for the transfer, all 20 updated layer rows across keys and underglow, and every keyboard press and release.

* Paired pends the lighting interrupt then the key interrupt before polling either socket. The bridge polls socket one first.
* During lighting uses SysTick reload 180 for a grant and 60 otherwise. The key interrupt must fall between the lighting interrupt and its rearm.
* Before USB pends the key interrupt after the last socket poll. During USB uses SysTick reload 40 and requires the interrupt inside the USB poll. In both cases the next socket poll handles the key and the following USB turn sends the report.

Two strict runs matched across 32 cases and 3,440 pairs. Per run, 688 key frames included 216 lighting grants, 216 data reads and 256 other overlaps. The existing 178 Focus and 32 staggered Lens cases also matched twice and reproduced the previous counts after sharing replay helpers. The default firmware image hash remained unchanged.

The [host test](../../firmware/dygma/defy/neuron-wireless/tests/usb/sockets/lighting_wired.rs) at `8fcc4ea` additionally swaps the two hands across both physical ports, delays either completion by one to three socket polls and uses four key slots per send. It checks 768 HID reports and 320 side specific lighting packets over 960 mixed pairs. It verifies the prior colours during incomplete upload, both full CDC replies with the first 15 readback turns blocked, and the typing hand's deferred lighting updates.

The ARM replay uses a fixed clock and the production bridge poll order with an empty housekeeping callback. It excludes timer work, real DMA, flash stalls and actual CS timing. Lighting always starts first in this timing sweep. The host test exercises both arrival orders without measuring instruction counts. These are simulation results only.

### Repeat the mixed replay

Use the development shell with QEMU and GNU objcopy available. Keep the example in QEMU.

```sh
set -eo pipefail
cargo build --locked --release -p neuron-inspect --example mixed-trace
cargo build --locked --release --target thumbv7em-none-eabihf \
  -p dygma-neuron-wireless --features device --example mixed-replay
elf=target/thumbv7em-none-eabihf/release/examples/mixed-replay
mkdir -p target/tables
objcopy -I elf32-little -O binary --only-section=.vector_table "$elf" target/tables/mixed.bin
timeout 300s qemu-system-arm -machine mps2-an386 -kernel "$elf" -nographic -monitor none -serial none -nic none -no-reboot \
  -device loader,file=target/tables/mixed.bin,addr=0,force-raw=on \
  -icount shift=3,align=off,sleep=off -accel tcg,one-insn-per-tb=on \
  -d exec,nochain -D /dev/stdout | target/release/examples/mixed-trace
```

The [analyser](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/tools/neuron-inspect/examples/mixed-trace.rs) prints all transaction peaks on stdout and actual key frame peaks by lighting phase on stderr. Turns count from one within each request. Use `--calibrate` only to inspect raw marker offsets. Strict mode checks phase and IRQ order, arm order, overlap coverage and the final success marker.

## Bounded CDC input

At `55d0501` the [CDC task](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/crates/usb-composite/src/cdc.rs) keeps the 64 byte endpoint and yields after at most 32 input bytes. Embassy can poll both sockets while the remaining bytes stay in the receive buffer. A chunk boundary already provides the yield before a bulk newline or after a reply. Bulk acknowledgement still runs separately. No settings borrow crosses the new yield.

**Peak wait for actual key frames during uploads fell by 38%** in the [mixed replay](#repeat-the-mixed-replay). Both strict runs matched across 32 cases and 5,136 paired completions. The 1,024 key frames overlapped 320 lighting grants, 320 data reads and 384 other exchanges. Case 27 peaked on socket two before USB during a macro upload on turns 205 and 135 for grants and data respectively.

| Maximum wait from interrupt to mock rearm | Previous | 32 byte steps |
| --- | ---: | ---: |
| Mixed key frame during upload | 5,653 | 3,479 |
| Mixed key frame across all requests | 5,653 | 4,336 |
| Any mixed key socket exchange including confirmation | 6,158 | 6,140 |
| Macro upload with late combined bindings, case 125 | 6,988 | 6,338 |
| Macro upload with paired lighting reads, case 141 | 8,718 | 6,627 |
| Colour readback with paired lighting reads, case 140 | 6,640 | 7,660 |

The mixed peak moved to the confirmation after the last key frame in case 25, turn 170. That turn includes colour acknowledgement and settings application. Profile these together with the pending keyboard report before adding another yield. Case 28 peaked for actual key frames on the first macro readback turn.

Colour and macro uploads now take 170 and 259 executor turns, up from 86 and 131. Readbacks still take 84 and 129. The halves advance on every turn, so the longer uploads change which lighting phase meets the next request. In case 140 a grant now overlaps the first colour readback turn, producing the highest wait in the full Focus suite. Later turns peaked at 6,759. The replay counts scheduling opportunities and guest instructions. Hardware throughput and timing margins remain unknown.

Both [full Focus runs](#reproduce-offline) matched across 178 cases and 23,423 paired completions. Reply packet counts and readback turns matched the previous build. Dense typing with playback covered 119 macro taps per sequence and each binding sequence covered 22 cycles. The 32 staggered Lens cases reproduced the previous counts twice, as did the 93 standalone SPI cases.

The [USB tests](../../firmware/dygma/defy/neuron-wireless/tests/usb/sockets/tables.rs) exercise seven table uploads, reset midway through a numeric token, multiple commands within a packet and rejected binary input containing command text. A reset discards the unfinished edit and unprocessed packet tail. A complete edit can still survive an interrupted acknowledgement. Check readback after reconnect.

## Final acknowledgements and colour readback

**Copying the completed table dominated both final writes.** With the [mixed workload](#repeat-the-mixed-replay), the colour copy occupied 69% of the key socket wait and the macro copy occupied 82%. The mock accepted each five byte acknowledgement in 45 guest instructions. These measurements use the unchanged `55d0501` firmware and the `8e4aa74` trace tools.

| Mixed case and turn | Key IRQ to rearm | CDC write | Apply settings | Copy within apply | HID write |
| --- | ---: | ---: | ---: | ---: | ---: |
| 25, 170 colour | 6,140 | 45 | 4,340 | 4,220 | 482 |
| 27, 259 macro | 5,930 | 45 | 4,979 | 4,844 | 0 |

The key socket interrupt arrived just before USB. The lighting socket had already rearmed. Relative to the interrupt, the CDC endpoint ran from offset 288 to 333 and [settings application](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/crates/usb-composite/src/cdc.rs) began at 358. The [Focus edits](../../crates/keyboard-settings/src/lib.rs) copied 1,780 colour bytes into the display at offsets 445 to 4,665 or 2,048 macro bytes into playback at 432 to 5,276. End offsets are exclusive. Counts include nested calls and the copy shim. The colour turn also sent the previous key report from 5,106 to 5,588. These endpoint counts measure mock driver execution only.

With both halves reading lighting, case 139 turn 170 spent the same 4,340 instructions applying colours. When the mock blocked IN in case 143, turn 170 returned pending without applying settings. Turn 178 applied them once the endpoint accepted the reply. The [USB test](../../firmware/dygma/defy/neuron-wireless/tests/usb/sockets/lighting_wired.rs) verifies both socket assignments. A refresh while blocked returns the old colours. Acceptance or USB reset and reconfiguration delivers all 20 edited rows to each half before another Focus query. Readback matches and no stale acknowledgement appears after reset.

### Why the readback peak moved

In case 140 turn 1, USB ran from offset 47 to 4,176 after injection. Formatting the first numeric fields started at 1,449 and the mock IN write began at 4,016. There was no settings application. Both halves requested lighting packets. Socket one rearmed at 5,919 and socket two at 7,660. Turn 4 also handled two grants but resumed an existing reply. USB returned at 2,931 and socket two rearmed at 6,415.

To isolate the change, a temporary ARM replay ran only the [paired lighting scenario](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/qemu/replay-guests/examples/focus-replay/lighting.rs) with USB first and IN ready. For each fresh pair, keep CDC input empty for 0, 1, 2, 3 or 84 initial turns while servicing both sockets. Then upload and read the colour map without resetting the lighting phase. Compare `55d0501` with just `cdc.rs` restored from `f74efe8`. Both runs of each build matched across 940 old and 1,360 new pairs. The isolated build changed code generation slightly.

| First readback phase | Previous socket 1 / 2 | Bounded input socket 1 / 2 |
| --- | ---: | ---: |
| Status | 4,570 / 5,001 | 4,608 / 5,039 |
| Grant | 5,880 / 7,621 | 5,918 / 7,659 |
| Data | 4,703 / 5,267 | 4,741 / 5,305 |

Without a delay the old upload ended on data and the new upload ended on status. The first read therefore moved from status to grant. Delaying the old upload by 84 turns matched all 84 new readback phases. Socket two then differed by just 38 instructions on the first turn and 2 to 5 thereafter. The original 6,640 peak was on turn 47. The new 7,660 peak reflects a different overlap. A fixed delay would only move the overlap for this particular schedule.

### Reproduce the timelines

Use the [Focus](#reproduce-offline) or [mixed](#repeat-the-mixed-replay) QEMU pipeline with the corresponding analyser invocation below. Keep the normal strict run for complete workload validation.

```sh
target/release/examples/mixed-trace --timeline 25 170
target/release/examples/mixed-trace --timeline 27 259
target/release/examples/focus-trace --timeline 139 170
target/release/examples/focus-trace --timeline 143 170
target/release/examples/focus-trace --timeline 143 178
target/release/examples/focus-trace --timeline 140 1
target/release/examples/focus-trace --timeline 140 4
```

Each row gives the offset, consecutive instruction count, first guest PC and symbol. Mixed timelines start at the key interrupt and stop before its rearm. Focus timelines start at injection and stop before the second rearm. Use LLVM disassembly of the same ELF to distinguish CDC and HID calls into the shared endpoint implementation. The existing `focus-trace --profile` sums by symbol across the same window. These totals matched the timelines for cases 139, 140 and both selected turns of 143. The strict 178 case Focus and 32 case mixed replays reproduced the previous counts.

The [following benchmark](#aligned-tables-and-the-readback-yield) covers both changes. Preserve pending replies, reset semantics and the old display until a complete edit can be applied. Treat all timings as simulated instruction counts.

## Aligned tables and the readback yield

**The longest mixed key socket wait fell from 6,140 to 4,193 guest instructions.** Both changes are enabled at `0896be6`. The [mixed replay](#repeat-the-mixed-replay) ran with one socket typing and the other reading lighting. The first two rows count only the copy inside settings application, including the ARM helper. The remaining rows measure interrupt entry to mock rearm.

| Measurement | Previous | Alignment only | Yield only | Both |
| --- | ---: | ---: | ---: | ---: |
| Colour copy, case 25 turn 170 | 4,220 | 1,485 | 4,220 | 1,485 |
| Macro copy, case 27 turn 259 | 4,844 | 1,697 | 4,844 | 1,697 |
| Final colour acknowledgement turn | 6,140 | 3,397 | 6,082 | 3,337 |
| Final macro acknowledgement turn | 5,930 | 2,780 | 6,190 | 3,038 |
| Colour readback peak, case 26 | 4,643 | 4,614 | 4,202 | 4,193 |
| Macro readback peak, case 28 | 4,336 | 4,311 | 3,730 | 3,721 |
| Actual key frames across all requests | 4,336 | 4,311 | 6,190 | 3,694 |
| All key socket exchanges | 6,140 | 4,614 | 6,190 | 4,193 |

Use `c4708fe` for the previous build and `5997f8f` for alignment alone. For the yield alone apply the `0896be6` diff to `c4708fe` in a temporary source copy. Use each build's matching replay and analyser. The extra colour readback turn puts an actual key frame on the final macro acknowledgement. Compare the [instruction timelines](#reproduce-the-timelines) to isolate the copy itself.

The parser buffer, [settings](../../crates/keyboard-settings/src/settings.rs), [display colours](../../crates/keyboard-engine/src/lighting.rs) and [macro playback](../../crates/keyboard-engine/src/macros.rs) now support four byte aligned copies. Both the replay and device disassembly show `__aeabi_memcpy4` for the 1,780 and 2,048 byte settings transfers. Aligning only the settings and destinations left a 1,925 instruction copy on case 25 turn 169. Aligning the parsed bytes and keeping all possible byte table destinations aligned reduced that copy to 1,485 and the full wait from 3,905 to 3,455. Settings application remains synchronous and atomic with respect to other executor tasks.

The [CDC task](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/crates/usb-composite/src/cdc.rs) yields after recognising a streamed numeric query and before formatting its first packet. The [USB tests](../../firmware/dygma/defy/neuron-wireless/tests/usb/sockets/tables.rs) check the acknowledgement, one intermediate turn and exact packet delivery for seven uploads and readbacks. A reset during that turn discards the reply and any trailing command. Scalar queries still reply immediately. Colour and macro reads take 85 and 130 executor turns with 84 and 129 packets. Uploads still take 170 and 259 turns.

In the [isolated phase experiment](#why-the-readback-peak-moved), both halves requested lighting on the first turn with no initial delay. With alignment alone the first colour packet took 7,634 instructions to rearm socket two. Adding the yield split the work across turns of 4,919 and 4,076. With two initial delay turns, the first packet met the grants on turn two and took 6,431. Across all five starting delays the worst readback fell from 7,634 to 6,759. The two turn delay itself regressed from 6,647 to 6,759. Each build reproduced twice. These counts do not establish physical timing or throughput.

Both strict runs matched across 178 Focus cases and 23,511 pairs. All reply packet counts matched the previous build. Case 140 fell from 7,660 to 6,644 on socket two. Its paused counterpart reached the same peak, with the first accepted packet on turn 10. The peak across all Focus cases was 7,660 previously, 7,634 with alignment alone, 6,829 with the yield alone and 6,644 with both. Dense sequences now cover 120 macro taps with playback enabled. Each binding sequence spans 23 complete cycles.

The 32 mixed cases also matched twice across 5,152 pairs. Of 1,032 measured key frames, 320 overlapped lighting grants, 328 overlapped data reads and 384 occurred during other exchanges. The final release in each scenario ran outside the measurement. Peak key frame wait specifically during uploads rose from 3,479 to 3,485. The 32 staggered Lens cases and 93 standalone SPI cases each repeated identically. The standalone peak moved from 5,522 to 5,525.

The largest remaining increase across the Focus suite was 231 instructions on socket two in both late Superkey uploads. Case 69 rose from 4,494 to 4,725 and case 73 from 4,488 to 4,719. With only alignment, case 69 took 4,424. The [matched runs](#matched-superkey-uploads) below explain the increase.

## Matched Superkey uploads

**The extra colour readback turn shifted fresh CDC packets onto the same turns as two SPI data frames.** The 231 instruction increase in cases 69 and 73 is reproducible on the original schedule. When the Superkey input, macro playback and SPI traffic start together, both sockets rearm sooner than at `c4708fe`. Keep the readback yield.

### Where the time went

The full replay at `0896be6` starts the Superkey upload at turn 255 of the dense typing sequence. Earlier builds started at turn 254. Sequence turns count from zero and upload polls from one. At sequence turn 271 both sockets complete 34 byte data frames. USB runs before the bridge and sends one keyboard report with no macro transition.

| Build | Upload poll at turn 271 | CDC input | Case 69 socket 1 / 2 | Case 73 socket 1 / 2 |
| --- | ---: | --- | ---: | ---: |
| Previous `c4708fe` | 18 | Buffered half | 3,752 / 4,494 | 3,746 / 4,488 |
| Aligned `5997f8f` | 18 | Buffered half | 3,679 / 4,424 | 3,673 / 4,418 |
| Aligned with yield `0896be6` | 17 | Fresh packet | 3,980 / 4,725 | 3,974 / 4,719 |

These are individual turns. Socket two ties its maximum here. Compare `focus-trace --timeline 69 18` on the earlier builds with `--timeline 69 17` on the current firmware and repeat with 73. In case 69 the first HID write moved from offset 2,706 with alignment alone to 3,007 with the yield. Both then took 1,718 instructions to reach the second rearm. In case 73 the write moved from 2,700 to 3,001. Of the 301 extra instructions before HID, 229 came from the [mock endpoint](../../qemu/replay-guests/examples/spis-replay/usb.rs) copying 64 bytes at offsets 199 to 428. The endpoint copy is specific to this driver. See the [Embassy OUT replay and device disassembly](cdc-receive.md) before interpreting the copy cost.

The final table edit on poll 147 reached 4,346 and 4,222 on socket two. Acknowledgement and settings application on poll 148 reached 3,346 and 3,349. The peaks occur earlier while receiving numeric fields.

### Matched controls

The [isolated replay](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/qemu/replay-guests/examples/focus-replay/typing.rs) at `5f32262` keeps both sockets and the 120 tap macro active for zero to three extra turns with no CDC input before each Superkey upload. Case 69 ticks on grants and 73 on data. The added turn on each older build matches the exact sequence turn, matrix state, SPI transaction, macro edge and HID delivery on the newer build. The delay is a test control only.

| Matched peak across 148 upload polls | Delay | Case 69 socket 1 / 2 | Case 73 socket 1 / 2 |
| --- | ---: | ---: | ---: |
| Previous | 1 | 4,126 / 4,780 | 4,120 / 4,774 |
| Aligned | 1 | 4,044 / 4,701 | 4,038 / 4,695 |
| Aligned with yield | 0 | 4,046 / 4,703 | 4,040 / 4,697 |

For each comparison, pair older delays 1, 2 and 3 with newer delays 0, 1 and 2. All 888 matched upload turns improved against the previous build, by 14 to 80 guest instructions on socket one and 11 to 77 on socket two. Against alignment alone, differences ranged from 60 fewer to 12 more on either socket. The matched peaks increased by two. The smaller replay changes code generation, so compare absolute counts within each replay.

Three strict runs per build matched across 1,184 upload pairs per run. Two normal runs reproduced all 178 cases and 23,511 paired completions with unchanged counts. The default application hash also matched `0896be6`. Each upload delivered 74 macro transitions and 148 HID reports, then completed readback. Both hands released at the end. The [analyser](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/tools/neuron-inspect/examples/trace/superkeys.rs) rejected traces missing a macro press, HID delivery, interrupt, rearm, CDC packet or final success marker.

### Reproduce the phase comparison

Use the [offline pipeline](#reproduce-offline) in the development shell. Set `DEFY_SUPERKEY_PHASES` only when building the replay example and use `focus-trace --superkeys` at the end of the QEMU pipeline. Leave it unset for the full suite. For older firmware, use the same two example sources and current host analyser. This builds three isolated ELFs in the ignored target directory.

```sh
set -eo pipefail
cargo build --locked --release -p neuron-inspect --example focus-trace
for rev in c4708fe 5997f8f 0896be6; do
  dir="target/superkeys/$rev"
  mkdir -p "$dir"
  git archive "$rev" | tar -x -C "$dir"
  git archive 5f32262 firmware/dygma/defy/neuron-wireless/examples/focus-replay{.rs,/typing.rs} | tar -x -C "$dir"
  (cd "$dir" && DEFY_SUPERKEY_PHASES=1 cargo build --release --locked \
    --target thumbv7em-none-eabihf -p dygma-neuron-wireless --features device --example focus-replay)
  elf="$dir/target/thumbv7em-none-eabihf/release/examples/focus-replay"
  objcopy -I elf32-little -O binary --only-section=.vector_table "$elf" "$dir/vectors.bin"
  timeout 240s qemu-system-arm -machine mps2-an386 -kernel "$elf" -nographic -monitor none \
    -serial none -nic none -no-reboot -device loader,file="$dir/vectors.bin",addr=0,force-raw=on \
    -accel tcg,one-insn-per-tb=on -d exec,nochain -D /dev/stdout | \
    target/release/examples/focus-trace --superkeys > "$dir/turns.txt"
done
```

## Alias rebuild during settings saves

[ARM settings replay](focus-storage.md#arm-settings-replay) identified a large final remap step. An initial eight row schedule added nine polls even for inactive rows and broke the matched playback trace. At `98f9285` the [alias scan](../../crates/keyboard-engine/src/entries/aliases.rs) skips rows without a candidate third slot, preserves the erased row terminator and processes up to eight candidates per step. A fully populated table takes eight additional yields. The old keyboard map remains active until publication.

The [phase comparison](#reproduce-the-phase-comparison) between `67dc9ab` and `98f9285` matched all 1,184 Superkey upload turns for cases 69 and 73. Both socket maxima fell from 10,689 / 11,364 to 6,793 / 7,468 guest instructions. Poll 147 cost 18 more instructions on socket two for each of the eight cases. Poll 148 saved 3,896 each. The other 1,168 socket two waits matched. All SPI phases, macro edges and HID delivery turns matched. All 178 normal cases also passed a separate block trace for event ordering only.

## Compact Focus window

The [instruction replay](#reproduce-offline) compared `caefa51` and `83d3b3c` with one instruction per translated block. All 178 cases matched on polls, first IN turn and packet count. The maximum waits remained 6,681 and 7,360 instructions for sockets one and two. Socket two improved in 61 cases, matched in 105 and regressed in 12. The largest increase was 51 instructions in case 24. Three late Layer Lens uploads improved by 141 each.

| Case | Transfer | Full socket two | Compact socket two |
| ---: | --- | ---: | ---: |
| 3 | Macro read | 3,340 | 3,352 |
| 24 | Superkey read | 3,070 | 3,121 |
| 79 | Deferred colour upload | 7,360 | 7,360 |
| 169 | Late Layer Lens macro upload | 5,243 | 5,102 |

Keep the [smaller window](../memory.md#compact-focus-replies) for its static RAM saving. A quick replay with the default TCG block size can confirm packet order but cannot measure instruction counts. These traces exclude physical interrupt and DMA latency.

## Direct decimal replies

The [formatter](../../crates/keyboard-settings/src/lib.rs) writes single digits and their space together. For longer values it counts decimal places and fills the reply backwards, leaving the trailing space. The unit test compares all 65,536 values with Rust decimal output at the end of the buffer and checks the preceding guard.

Four independently linked ARM builds ran the 178 Focus cases using one guest instruction per translation block. All matched case order, poll counts, first reply and packet counts. The results compare per case maximum rearm delays against the original temporary digit array and slice copy at `7bba47a`. Counts were identical across sockets.

| Trial | Improved | Tied | Slower | Largest increase |
| --- | ---: | ---: | ---: | ---: |
| Special case single digits only | 6 | 142 | 30 | 66 |
| Direct output for every width | 36 | 142 | 0 | 0 |
| Direct output with single digit shortcut | 36 | 142 | 0 | 0 |

The last trial had the largest aggregate reduction. On socket two, macro readback fell from 3,352 to 2,504 instructions, colours from 3,830 to 2,708 and combos from 4,428 to 2,380. Case 140 with lighting fell from 6,795 to 5,724. Overall peaks remained 6,681 and 7,360 at case 79. No reported later packet or housekeeping maximum increased.

The [wired journal](focus-storage.md#wired-journal-under-usb-traffic) peaked at 5,397 / 6,152 on the default build and 5,398 / 6,153 with N2. Both peaks moved from turn 60 to turn 290. Total guest instructions over 490 turns fell to 6,304,313 and 6,305,052. Both builds still delivered the same 452 reports through the HID stall.

## Fixed setting lookups

The [queued edit](focus-storage.md#queued-edit-after-blocked-cdc) already yields between commands. On turn 343 of N2, 676 guest instructions were in `Settings::value` and 1,222 in `memcmp` across all callers. Resolve fixed settings at compile time using the existing scalar table. Incoming command names still use the live parser. No yield was added.

The second socket peak for split service fell from 7,035 to 5,735 instructions on default and from 7,001 to 5,701 on N2. The combined peaks moved to turn 290 at 7,378 and 7,379. The second save was unchanged. Both schedules passed the keyboard and CDC comparisons. In the separate 178 case benchmark, two populated uploads improved by 285 instructions, 169 cases tied and seven increased by three or six on both sockets. No packet counts, poll counts, later packet maxima or housekeeping maxima changed. Case 79 still peaked at 6,681 / 7,360.

## Combo upload normalisation

The [offline replay](#reproduce-offline) compared `6623555` with `d2b58a4`. The 178 cases matched on poll counts, first reply and packet counts. The second socket peak remained 7,360 guest instructions in case 79. Cases 12 and 27 with empty combo rows increased from 4,282 to 5,021. Cases 31 and 33 with populated rows increased from 5,833 to 5,865 and 5,746 to 5,778 respectively. The other 174 socket two peaks matched.

Writing each complete row directly to its destination removed most of that cost. Returning an entire normalised array by value was discarded after the second socket reached 13,361 instructions. In the direct version an inverted range check compiled to an extra shift per populated record. Testing for invalid actions directly restored the original comparison in `Combos::configure`.

With the idle byte fix at `617458f` and the direct row change, cases 31 and 33 matched the prechange 5,433 / 5,833 and 5,346 / 5,746 respectively. Cases 12 and 27 measured 3,903 / 4,303, down 718 on both sockets from `d2b58a4`, still 21 above `6623555`. The remaining 176 socket two peaks matched `6623555`, as did all poll counts, first replies and packet counts. The maximum remained 7,360 in case 79. This is QEMU instruction counting, not elapsed hardware time.

## Combo prefix timing

Set `DEFY_COMBO_PREFIXES=1` when building the ARM example in the [offline pipeline](#reproduce-offline) and pass `--combos` to the analyser. The guest supplies count 32 and successively longer prefixes of 32 six member rows with action 6. It repeats with the acknowledgement held for one poll. The analyser requires both interrupts and both rearms before the acknowledgement, one extra poll when paused and a final success marker.

Using `a3b539c` with only `combos.rs` from `617458f` as the control, direct row writes improved **all 578 cases on both sockets**. All 7,043 paired polls matched in count. A repeat gave identical results. The largest saving was 1,969 instructions for the count alone. The peak ready delay moved from 7,086 / 7,480 instructions with ten fields to 5,444 / 5,838 with 26 fields, a 64 byte line ending partway through the third record. The paused peak moved from 6,199 / 6,593 at ten fields to 5,344 / 5,738 at 289 fields. This measures simulated guest instructions through rearming. The separate release guest checks the stored contents and replies.

### Macro cancellation and early installation

The [instruction replay](#reproduce-offline) compared `260907c` with `500ce64` over 178 Focus cases and 23,511 paired completions. Poll counts, first replies, packet counts and housekeeping maxima matched. Socket one improved in 69 cases and tied in 109. Socket two improved in 70 and tied in 108. Neither had a higher case maximum. Case 127 improved by 57 instructions on both sockets. Case 125 fell from 4,803 / 5,482 to 4,748 / 5,427. Peak rearming stayed at 6,681 / 7,360 in case 79.

With `MODE=1 SPLIT=1 TRACE=1` the RAM journal guest kept all 452 reports. With SPI before storage the socket two peak was 5,733 by default and 5,740 with N2. Combined service measured 7,380 and 7,386. The separate interruption runs passed 1,704 saves, 2,604 repeat cuts and 1,752 repair edits per build. These counts are specific to the linked guests and the simulated workload.
