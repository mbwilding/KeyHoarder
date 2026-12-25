# Defy half battery telemetry

[Monitor](../firmware/dygma/defy/rp2040/src/power.rs) processes readings from the half’s coprocessor. It only issues read requests. It does not configure a charger, drive GPIOs or provide battery protection. No physical charging, discharge, current draw or low voltage cut-off has been verified. The monitor alone cannot establish that a half is ready to install.

## Scanner size and recovery rehearsal

Run `nix develop -c firmware/dygma/defy/rp2040/layout/budget.sh` with the stock 2.6.0 package at the path below. The [size check](../firmware/dygma/defy/rp2040/layout/budget.rs) links each path with both lighting drivers. Its entry loops without starting either driver. The build omits the metadata required by the wired packager. These are estimates for two separate paths, not a combined installable image.

| Path | Code bytes | Estimated package bytes | Erase pages | Sum of stack records |
| --- | ---: | ---: | ---: | ---: |
| Cabled battery monitor | 19,444 | 24,064 | 6 | 7,496 |
| RF scanner | 35,548 | 40,192 | 10 | 15,740 |

The RF measurement and sealed builds both use Cargo optimisation level `z`. The measurement with `s` took 42,496 bytes and exceeded ten pages. Both paths use 416 bytes of BSS and reserve 16,384 bytes of stack. The stack records are compiler estimates. The package calculation includes 4,096 bytes for the seal page and 512 bytes before code, rounded up to 256 bytes. The [live recovery service](../crates/defy-half-loader/src/rescue.rs) still allows four pages only.

The [offline transfer](../crates/defy-half-loader/src/paged.rs) checks the published loader geometry, page order, lengths and page digests before erasing each page. It checks the program and erased padding by reading them back before writing the seal. The [tests](../crates/defy-half-loader/tests/recovery.rs) use synthetic packages from 23,808 to 49,664 bytes, including the full six and ten page spans. Set `DEFY_DOCK_IMAGE` to the sealed dock image to check the final 13 page case against that build. They interrupt each erase and write halfway through and after completion with a lost reply. Across both addresses, all 3,980 interrupted installs and 3,668 interrupted stock restores returned to the expected 221,184 bytes on retry. Corrupt, missing and reordered pages and damaged readback padding failed before sealing.

The [simulated Neuron](../firmware/dygma/defy/neuron-wireless/src/recovery/paged.rs) accepts a local plan with pinned package, source and final digests. It reads all 221,184 bytes before requesting confirmation for the selected half. Each page has its own index and three second transfer deadline. The simulator checks the full result before sending the launch command. Stock recovery can replace an interrupted prefix of six or ten pages only when every byte beyond that span still matches stock.

The session selects an entry by half, operation and scanner package SHA256. The host cannot supply page hashes or an erase length. Unknown or duplicate requests stop before reset. The [desktop transfer](../crates/defy-half-loader/src/paged/client.rs) and Neuron separately check the source and select the smallest approved prefix that covers all changes. Both check the complete result before launch. The ordinary installer has no access to this protocol.

A wired return uses `REWIRE` and `WIREDP` for request and confirmation. Stock uses `RESTOR` and `STOCKP`. Each tag includes the side. A request for one destination cannot authorise the other, even if the package digest matches. A matching image stops before erase. The Neuron accepts the selected write range only after confirmation and clears it before resetting the halves. The desktop sends one header with the request and one numbered frame per page. Tests split writes into seven byte fragments, combine headers with data, corrupt both readbacks and cross confirmations. A bad first read prevents erase. A bad final read prevents launch.

The [USB tests](../firmware/dygma/defy/neuron-wireless/tests/capture/recovery/paged.rs) include standalone synthetic fixtures. To include the published stock package and the saved wired build at `target/half/defy-bright-lab.bin`, run `cargo test --locked --release -p dygma-neuron-wireless --features half-recovery --test capture recovery::paged -- --include-ignored`.

Run `nix develop -c cargo xtask scanner-budget` to compare the normal ARM build with a [scratch build](../firmware/dygma/defy/rp2040/layout/controller.py) containing four fixed plans. The two install plans use the measured ARM code with blank headers and the saved wired scanner digest. The other two restore the matching stock prefix. The check looks for all 48 digest entries in the linked flash bytes. With `--monitor`, the six plans include two direct wired returns and the check covers 72 entries. Some entries repeat. Scratch applications stop before peripheral initialisation. The selector is linked for measurement only.

| Neuron measurement | Application bytes | Static RAM bytes |
| --- | ---: | ---: |
| Radio trial | 150,128 | 49,148 |
| Radio trial with four recovery plans | 159,024 | 49,148 |
| Radio trial with six recovery plans | 159,936 | 49,148 |
| Wired recovery with six plans | 119,016 | 48,032 |

The radio trial with all six plans exceeds the guarded application span of 147,456 bytes. The [runner](../tools/xtask/src/trial.rs) also checks a separate wired recovery build with key confirmation against that boundary. The `paged-recovery` feature enables the extended address checks. The default firmware retains the four page limit. Neither build establishes recovery for the separate radio chip. See [remaining hardware checks](#pins-and-remaining-checks).

The [temporary wired application](neuron-flash.md#temporary-scanner-recovery) uses the same six plans with the coordinated update path disabled. Its 110,776 bytes leave 36,680 bytes below the guarded limit. The desktop tool checks the ordered page, body, source, destination and package hashes for every plan. The read check compares the complete wired image and sends a zero confirmation to cancel before erase. Simulated comparisons on each side accepted the expected bytes and rejected damage in the last byte without issuing a write.

### Cortex M4 recovery replay

Run `nix develop -c cargo xtask scanner-budget --replay` with the stock package and the pinned `target/half/defy-bright-lab.bin`. The [runner](../tools/xtask/src/trial/scanner.rs) builds a separate [QEMU guest](../qemu/scanner/main.rs) in the scratch copy. Only the guest can access the simulated scanner flash. It runs the compiled page transfer, fixed catalogue, Embassy executor and CDC class. The [USB endpoints](../qemu/scanner/usb.rs) send page data in fragments of up to 41 bytes. The guest verifies the restored stock image against the backup. With `--replay`, both install fixtures have blank headers and skip boot validation.

All 16 cases passed. Each half completed battery and RF installs and both restores. Four cases corrupted the second page and stopped after a single erase without launching. Four more started with the first three or seven RF pages interrupted on either half, with an erased seal. Recovery selected six or ten pages respectively and restored the stock bytes.

With `--monitor`, eight additional cases exercise the direct wired return on both sides after a complete install or an interrupted write. Each of the 24 cases checks the address boundary again after the session. A fifth page erase must then be rejected.

The guest filled the stack region with a marker and checked the lowest overwritten word after each session. PendSV triggered a higher priority SysTick during USB and loader operations. Each case recorded 6,336 to 14,300 nested exceptions and 2,720 bytes of stack use. Reserving the full controller main frame of 9,608 bytes separately left 31,708 of 44,036 bytes, above the 12,288 byte test threshold. This is an estimate. A marker cannot detect untouched stack allocations. Physical USBD interrupts, bus timing and electrical behaviour are outside this replay.

### Sealed battery monitor replay

Run `nix develop -c cargo xtask scanner-budget --monitor` with the same inputs, `uv` and the firmware history mirror at `official/boot-audit/firmware-history.git`. Only the scratch build uses the [monitor entry point](../firmware/dygma/defy/rp2040/layout/monitor.rs). The test uses an 8 ms quiet period, a 200 ms reply timeout and the wired brightness limits of 255. These are simulation parameters. The 24,576 byte image contains 19,800 code bytes and occupies six pages. The live updater still permits four.

The [startup replay](../firmware/dygma/defy/rp2040/layout/monitor.py) runs the stock loader in Unicorn with modelled peripherals and a substitute CRC routine. It checks 14 loader decisions across cold start and update completion, plus 257 partial seal lengths. Each simulated half boots the same bytes. A scripted 3,850 mV reading produces 51% and status 1. Each hand runs a good start, a silent radio and ten faults at each of the three initial reads. All 64 runs check keys and lighting through the first watchdog feed, about 100 ms. None of the failed starts reports a battery level. The replay checks the transmitted bytes against empty payload requests for setup commands 1, 4 and 5 and battery commands `0x25`, `0x22` and `0x21`. No radio firmware or charger write appears in these traces. Two further runs continue for 4.3 simulated seconds. The chip misses three rounds of mode, status and voltage requests. Both scanners send `0xfe` for the stale level and status. The fourth round restores status and delays the 4,050 mV reply by 75 ms. A GPIO 24 rising edge wakes the scanner, which reports 100% after 1,138 simulated microseconds. During the delay each press and release reaches the cable after 3,384 microseconds. The corresponding red and green key LED frames follow 1,355 microseconds later. These timings describe the emulator clock only. The model does not measure physical bus timing or cell capacity.

With the earlier 30 ms deadline, delaying any one setup reply by 75 ms left the monitor without readings on either hand. The monitor now allows the same 200 ms as the RF scanner. In 18 additional runs, a GPIO 24 edge after 75 or 195 ms completed setup without repeating any command. At 210 ms the late reply no longer completes setup. The monitor starts a fresh sequence after the retry delay. Each run lasted 500 ms and delivered the wired press and release within 6 ms.

The [cabled monitor](../firmware/dygma/defy/rp2040/src/board/shared.rs) retries setup once after a timeout or radio restart. It clears the SPI session and waits 250 ms before the first status request. The delay is a trial setting, with no measurement of the installed loader. A second failure leaves readings unknown and disables radio ready interrupts. A successful setup allows one retry for a future interruption. The mixed and dock scanners use separate recovery logic.

Across both hands, 28 startup runs covered silence, lost replies and restart frames at each setup stage, with both successful and failed retries. Another 12 runs injected a restart during mode, status or voltage refresh. The monitor reported unknown level and status in place of 51%, then either reported a fresh 100% or remained unknown on a second restart. Each simulated press and release reached the cable within 6 ms. These checks do not establish physical start times or battery accuracy.

### Battery refresh with ready held high

Previously, if the radio replied busy and GPIO 24 stayed high, the scanner could wait indefinitely for another rising edge. The [cabled battery path](../firmware/dygma/defy/rp2040/src/coprocessor/spi.rs) now drops the unsent request at its 200 ms deadline and checks status once if the last ready sample is high. A second busy response waits for a real signal. With ready low the scanner still waits for an edge. A granted write is never repeated by this check.

The [sealed monitor replay](../firmware/dygma/defy/rp2040/layout/monitor.py) held GPIO 24 high on both hands and truncated each setup reply at every internal byte boundary. All 72 cases completed a fresh setup. A further 24 runs tested busy replies `83` and `84` during mode, status and voltage refresh. A clear status let the next refresh complete. Continued busy responses caused the voltage to expire with no more bus traffic to the radio. Wired presses and releases reached the cable within 6 ms in simulation. The host test also covers a refused grant across clock wrap and a later edge.

A truncated voltage reply could cause the decoder to consume the start of the next mode reply. The scanner then continued averaging readings from two power modes. When a cabled query expires, the [decoder](../firmware/dygma/defy/rp2040/src/coprocessor/spi/burst.rs) drops an incomplete reply identified by its matching command before sending the next request. The host test checks that unrelated frames survive. In 50 more ARM cases, the model truncated mode, status and voltage replies at every internal byte boundary with ready held high. The next refresh changed all three values. Both hands reported the new 100% level and status 2 in every case.

### Radio restart across a battery timeout

A restart message may begin in a new SPI read before an incomplete battery reply expires and finish after the deadline. The [decoder](../firmware/dygma/defy/rp2040/src/coprocessor/spi/burst.rs) keeps the restart prefix separately when discarding the expired reply. It still checks the complete message before signalling a restart. A valid enclosing frame arriving before expiry still takes priority.

The host test covers 7,168 combinations of identifiable partial battery replies, restart fragments and timeout positions. Each delivered exactly one restart. In the [sealed scanner replay](../firmware/dygma/defy/rp2040/layout/monitor.py), the previous monitor sent a voltage request instead of restarting setup. The new build passed all seven splits on both hands. The model interrupted a mode reply after six bytes and delivered the restart across the 200 ms deadline. Each hand reported unknown level and status before fresh readings. The wired press and release reached the cable within 6 ms in simulation.

A new SPI read starting with `D` cannot continue a partial restart marker. The decoder drops an abandoned prefix if the enclosing reply expired or the buffered header already identifies a restart. For one to three standalone bytes, the [frame decoder](../firmware/dygma/defy/rp2040/src/coprocessor.rs) waits until the first header is invalid before resuming at a new `DS` delimiter. For longer fragments the decoder recognises the exact restart prefix and resumes at the next `D`. On a checksum failure the decoder requires a complete fixed header and an exact prefix of the empty restart or successful write acknowledgement. It checks the following frame independently before delivery. The host test checks 2,254 combinations of prefix length, following frame and chunk size across battery status, both radio pipes and a fresh restart.

The previous sealed monitor lost the status change after a six byte restart prefix. Both simulated hands now accept the next status and voltage replies at all seven split points without restarting setup or reporting unknown readings.

### Battery monitor recovery

The [interruption test](../crates/defy-half-loader/tests/recovery.rs) matches the six plans against the generated catalogue before simulating either hand. It interrupts each erase and block write halfway and after completion. For each hand and each catalogue, the battery monitor covers 204 interrupted installs, 204 interrupted stock returns and 204 interrupted wired returns. Recovery starts with the widest return request, as in the desktop tool. A page comparison independent of the scanner audit checks the last changed page. Matching targets need no write. Every other battery case selects only the first six pages at `0x5000..0xb000`, even when the largest plan permits ten or thirteen. Both stock and wired returns must reproduce the full 221,184 byte target.

The test models the RP2040 loader remaining accessible through the Neuron. It does not exercise a failed radio loader, loss of power on the shared bus or physical brownouts. The [hardware checks](#hardware-verification-before-an-rf-trial) still apply.

### Sealed RF scanner replay

The same `--monitor` command also builds a separate RF scanner in the scratch workspace. It uses a synthetic address of `0x12345678`, an 8 ms quiet period and a 200 ms timeout. Before the lighting change the release size setting `s` produced 42,752 bytes with startup included. The earlier `z` build contains 35,572 code bytes and occupies 40,192 bytes, leaving 768 bytes in the ten page recovery span. SHA256 is `a6378f426e4a70ade0a177e8b12ffc19707ed46681f63bd355d1da8fb25e9fe9`. The compiler reported 15,820 combined stack bytes. The healthy replay touched 9,824 of 16,384 reserved bytes. Neither measurement bounds every path.

The stock loader replay checks the same 14 decisions and 257 seal lengths for RF. For each side the [scripted radio](../firmware/dygma/defy/rp2040/layout/monitor.py) checks setup, address, pipe, device ID, the handover offer, lighting, battery reports and the key matrix. Over 900 simulated milliseconds a column wake produces a press, release and a second released snapshot. The press and release frames reached SPI after 2,120 and 3,120 simulated microseconds respectively. The three tick debounce uses a millisecond clock, so the first tick can be partial. No wired transactions were allowed. A silent radio, missed reply, incorrect checksum or restart during the probe leads to the board error loop with the bus deselected.

The previous RF build stopped at 57,137 µs when one to three bytes of a restart preceded the press acknowledgement. Neither simulated half sent the release. A separate test also reproduced the stop for four to seven bytes in the same read. The revised build checked all seven prefixes immediately before and immediately after the press acknowledgement on each side. All 28 cases matched the clean matrix timings. Another 1,188 host cases kept valid split frames intact, including command bytes that resemble a delimiter.

With `--monitor`, the Neuron guest now installs the combined cable and RF scanner alongside the separate battery test. The RF only scanner remains a standalone radio test. The [interruption test](../crates/defy-half-loader/tests/recovery.rs) starts with the wired prefix and stock suffix, then uses the actual combined package. It cuts every erase and write partway through and after completion with a lost response. It also interrupts each operation of the ten page stock return. For each hand the simulation covered 340 interrupted installs, 340 interrupted stock returns and 340 interrupted wired returns. All three complete transfers also passed.

The [host model](../crates/defy-half-loader/src/paged.rs) checks both return paths after every interruption. It compares the last changed page with an independent scan, chooses the smallest suitable recovery plan and verifies all 221,184 bytes after recovery. Matching images need no writes.

The Neuron guest parses each installed scanner image and verifies stock restores. This standalone replay supplies scripted replies in place of the radio and Neuron. It cannot establish physical latency, pairing, current draw or over the air communication. The test address must stay in simulation.

### Partial write acknowledgements during cable changes

In the [handover simulation](../firmware/dygma/defy/rp2040/src/board/tests/usb/mixed.rs), a three byte reply to the Ctrl press at 200 ms survived cable attachment at 250 ms. The previous decoder rejected the next header at 752 ms, two milliseconds after unplugging. The revised decoder waits for evidence that the original frame cannot complete before dropping its prefix. It preserves valid status codes containing `D` or `DS`. The [decoder tests](../firmware/dygma/defy/rp2040/src/coprocessor/spi/burst.rs) cover 450 following replies and 63 valid split acknowledgements.

All 252 host cases produced three complete Ctrl+P sequences. They cover three reply timings and attachment of either or both halves. Each combination includes an intact control and all nine truncation lengths on the left, right and both sides together. The mixed scanner contains 36,352 bytes of code and fills the 40,960 byte package including headers. No additional pages are available in the ten page plan.

The paired ARM replay also cut both acknowledgements as the cables came out during Ctrl+P. It kept three, six or nine bytes at the three reply timings. All three cases passed the ordered USB report and timing checks.

The [restart simulation](../firmware/dygma/defy/rp2040/src/board/tests/usb/restart.rs) covered 216 combinations of partial acknowledgements, reply timing, scanner side, disconnect visibility and release timing. No held shortcut repeated and the second tap always reached USB. When the Neuron saw the disconnect at 240 ms, USB released the shortcut at 241 ms. Without a visible disconnect, a physical release at 242 ms reached USB at 253, 254 or 265 ms depending on fragmentation. This includes the decoder’s 4 ms wait to distinguish a restart from an incomplete reply. A later release at 340 ms reached USB at 344 ms.

The [sleep test](../firmware/dygma/defy/rp2040/src/board/tests/usb/sleep.rs) cut each of the three release acknowledgements at all nine partial lengths on both hands with three reply schedules. All 162 runs released at 244 ms, dimmed, slept and woke for a second tap at 2500 ms. USB reported the second tap at 2504 ms and released it at 2534 ms.

### Watchdog and cable recovery

After each failed RF probe the [watchdog model](../firmware/dygma/defy/rp2040/layout/replay.py) checks the two second timeout, reset selection and scratch marker. It runs the stock loader decision and starts the same image with the modelled reset reason and retained marker. If the radio responds on that attempt, both sides resume the full key, lighting and battery sequence. A second failure consumes the retry. The next startup stops before any peripheral writes or watchdog reload. The model supplies the reset and scratch state. It cannot verify physical retention through the loader.

The [register test](../firmware/dygma/defy/rp2040/src/board/tests/shared/pairing/sleep/wireless.rs) supplies a cable after an initial RF timeout and verifies layer press and release on each side. Separately, the [Neuron USB test](../firmware/dygma/defy/rp2040/src/board/tests/usb/restart.rs) starts connected, silences the radio during a restart and connects the cable after the timeout. The scanner can now detach while the radio still needs startup. It waits for a fresh restart event before transmitting again. Changing the pairing in that state remains blocked.

Across both sides and three reply timings, the radio restarted before, at or after cable removal. All 18 sequences produced one press and release on cable and another pair over simulated RF. The late restart case also discarded a tap made during the outage. The host model supplies cable state and the restart event. The standalone RF image cannot detect an attached cable or recover a persistently silent chip by itself.

### Paired ARM scanners and Neuron USB

The `--monitor` command also runs [two emulated RP2040s](../firmware/dygma/defy/rp2040/layout/rf_peer.py) against the [Neuron host test](../firmware/dygma/defy/rp2040/src/board/tests/usb/arm.rs). Both boot the sealed RF image through the published loader. The Rust test models the two coprocessors and connects their SPI transactions to the Neuron RF pair, selector, lighting and USB tasks. GPIO 24 can wake an idle scanner even if the notification falls exactly on a simulation step boundary. Previously that case could wait until the next watchdog service and miss an entire layer hold.

Six cases cover three reply delays and fragment sizes with and without loss of the first release packet from each layer key. Left Ctrl and a right hand letter produced four ordered USB reports. Holding and releasing each layer key changed the key lights and all 53 strip pixels on both halves. In this model the corresponding key frames arrived within 23 microseconds of each other. The longest delay from a key transition was 8,377 microseconds with all packets delivered and 11,354 with a lost release. These values describe simulated time, not physical latency.

At 450 ms the model restarts both radio chips and exchanges the two simulated voltages. Both halves keep the base colours while reconnecting. The Neuron reports 51% left and 64% right before the restart and 64% left and 51% right afterwards. A second shortcut produces the same USB sequence.

The left radio restarts at 890 ms while Ctrl and the letter are held. The Neuron releases Ctrl at 891 ms and the letter on its physical release. At 1,190 ms a right restart releases the letter first and Ctrl remains down until physically released. Neither disconnected input replays on rejoin. A final shortcut produces the original four reports. This accounts for the first 20 reports and three pipe openings per side. Previously the restarting side went dark for 40,041 to 99,036 simulated microseconds. Each side now emits exactly six frames per driver in each case, including initial black, the base colours and four layer changes.

An awake scanner keeps the last physical frame for up to 150 ms after a radio restart. This allows about 51 ms beyond the longest observed interruption. The scanner clears stale input immediately and cancels queued strip refreshes while servicing transfers already in progress. A fresh lighting mode can replace the frame early. Repeated failures cannot extend the deadline. [Host tests](../firmware/dygma/defy/rp2040/src/board/tests/usb/restart.rs) cover a queued refresh, a layer change during recovery and a silent chip on either side. [Radio tests](../firmware/dygma/defy/rp2040/tests/radio.rs) cover clock wrap, sleep and explicit disconnect. This does not explain a blackout on a physical wired keyboard.

The test sets wireless idle and sleep delay to one second each. Both hands go dark around 2,437 ms. Both radios restart at 3,600 ms. Previously the lights came on around 3,641 ms with the fastest replies. The [controller](connection.md#rf-idle-lighting-and-side-sleep) now preserves sleep through the restart. Both hands stay dark until Ctrl at 3,900 ms. The key lights return within 12 simulated milliseconds. At 3,652 mV (20%) all 53 underglow pixels stay off. At 3,662 mV (21%) all 53 return to the base colour. The cases swap which side has the lower reading. The wake shortcut and a repeat at 4,200 ms bring the total to 28 USB reports and four pipe openings per side in each case.

The controller code runs on the host. Radio propagation, vendor gateway timing, physical power and cable detection are outside the model.

### Automatic cable detection on the bench

The separate `mixed-budget` build of the [scanner](../firmware/dygma/defy/rp2040/src/board/idle.rs) shares the SPI bus between the radio, Neuron and key lights. It checks for a cable on existing wakes, at least 95 ms apart while disconnected. A candidate needs two consecutive replies of length two with status `80`, `82`, `83` or `85`. The second probe waits for bus rearming. Radio transfers and pending key work take priority. This is a periodic check for cable presence. It adds no separate periodic wake.

The scanner gives up the cable after 16 retries with no response, three failed transactions or 300 ms without completing the handshake. Waiting for three complete sets of retries lost four short taps in the slowest simulation. The [host tests](../firmware/dygma/defy/rp2040/src/board/tests/usb/mixed.rs) now check 96 taps across both sides, eight timings after unplugging, 6 and 30 ms presses and three reply schedules. Every press and release reached USB within 20 simulated milliseconds. Separate tests check held shortcuts, malformed headers and radio restarts.

In nine paired ARM cases the simulated cable appeared at 2,400 ms while the halves were asleep. The Neuron recorded the wired connection at 2,404 ms and RF ownership at 2,849 ms after removal at 2,800 ms. These times depend on the wake schedule. All 108 USB reports arrived in order. The model supplies SPI replies without telling the scanner which transport to use.

The [startup replay](../firmware/dygma/defy/rp2040/layout/monitor.py) checks both hands with a silent chip, missing and corrupt replies, restart notifications and blank pairing addresses. It injects faults separately at each of the three startup queries. All three SPI chip selects are high before selecting the radio. With a saved address the first radio selection is at 9,072 simulated microseconds. The mixed scanner waits for the existing deadline after a corrupt reply and falls back to the cable after timeout. Its first wired snapshot arrives at 213,498 microseconds. A restart during setup used to abandon RF and give a wired snapshot at 13,498 microseconds. The scanner now repeats the status probe on that event. If the radio then goes silent, the first wired snapshot arrives at 104,498 microseconds. All 24 cases deliver a wired press and release. The standalone RF build still stops on those failures.

The [paired ARM replay](../firmware/dygma/defy/rp2040/src/board/tests/usb/arm.rs) also supplies an empty `4001` at 310 ms on the left and 510 ms on the right after an initial timeout. With no cables both pipes register by 620 ms, pass Ctrl+P at 640 ms, go dark at idle and switch to cable at 2,404 ms. When already cabled, the initial press and release go over the wire while the radios start. Both scenarios return to RF at 2,849 ms after unplugging at 2,800 ms across all three simulated reply timings. The event times are test inputs.

With the rising interrupt suppressed and GPIO 24 held high until radio selection, the same ARM images selected the radio after 90,727 to 91,077 microseconds without cables and 11 to 761 microseconds with cables. In the uncabled test the slowest reply profile was still connecting at 620 ms. Both pipes registered by 740 ms across all profiles and passed Ctrl+P at 760 ms. These delays are from the scripted startup signals to the first SPI selection. They do not measure key latency.

With neither an edge nor a high level, neither scanner read the radio identity or opened a pipe before 900 ms. One edge per side at 900,100 microseconds, without another restart frame, registered both pipes by 1,030 ms. Ctrl+P passed at 1,050 ms, over cable at 2,650 ms and over RF at 3,100 ms. The simulated radios retain the original frames. A permanently silent line remains a risk.

In a separate case the test bus returns the preloaded idle status on the first pending read and supplies another rising edge after each pending status or read request. The [scanner replay](../firmware/dygma/defy/rp2040/layout/rf_peer.py) checks both hands register by 620 ms and deliver Ctrl+P at 640 ms, again over cable and again after returning to RF. The model uses synthetic edges with no hardware delay.

The [link test](../firmware/dygma/defy/rp2040/src/board/tests/shared.rs) covers a missed second interrupt. If a high level woke an idle link and the first status is the preloaded `02 82`, the scanner requests one more status while the last sample is high. An already pending notification uses the usual path. If the second reply is also idle, a stuck high line cannot start another transfer. A fresh edge still wakes it. This does not retry a write.

A malformed status used to reset the saved GPIO 24 level along with the transaction. With the line held high and every reply `ff ff`, mixed image `fb1e756c` made 25,000 status reads in 75 simulated milliseconds. The [session reset](../firmware/dygma/defy/rp2040/src/coprocessor/spi.rs) now keeps the sampled level across protocol errors and transfer timeouts. A new rising edge or a low followed by a high can still wake the scanner.

The [startup replay](../firmware/dygma/defy/rp2040/layout/monitor.py) supplies low and high levels with and without a latched rising edge on each side. Both builds armed and sampled the input after the quiet period, before selecting the radio. The cabled monitor test stops at selection. Over 500 simulated milliseconds the mixed scanner made one status read with a quiet low input and two with an initial notification. All eight mixed runs returned to cable within 225 ms, reported a press and release and sent no battery reading. The emulator injects interrupt flags. It cannot confirm physical pin configuration, voltage or signal timing.

The previous ARM build stayed detached when the model supplied that idle status and held the line high without another edge. The new images passed both cabled and uncabled runs for all three reply timings. Both hands read the next status within two simulated milliseconds of the first selection. The initial watchdog wake delay above still applies. The paired suite now covers 81 cases.

The [timed replay](../firmware/dygma/defy/rp2040/src/board/tests/usb/timed.rs) adds 36 runs of ten seconds each to `cargo xtask scanner-budget --monitor`. It executes the mixed scanner ARM image on both simulated halves and runs the Neuron RF session on the host with a simulated gateway, clock and USB endpoint. Each radio reply delay of 0, 100 and 350 µs covers cold and warm starts with both hands on RF, only the left hand cabled or only the right hand cabled. For each warm start with one cable the cabled radio refuses to stop. The cable is either present at startup or attached at 80 ms. Both hands use the candidate scanner, including the cabled hand.

Each run checks 14 USB transitions across three Ctrl+P shortcuts and a final held key. When the right hand used RF, the model dropped the first P release at 295 ms. With the right hand cabled it dropped the first wireless Ctrl release at 320 ms. USB reported each missing release seven milliseconds later. Shutdown released the final wireless key (P or Ctrl) at 10,000 ms. At 450, 1,300 and 9,900 ms the expected battery readings are 51% on the left and 64% on the right. A half whose radio refused to stop must report an unknown level at all three checks. The replay checks both sets of key colours and all 53 pixels on each strip across layer changes, idle and wake. These results do not establish electrical limits or physical RF timing.

Nine [paired handover cases](../firmware/dygma/defy/rp2040/src/board/tests/usb/arm.rs) combine a high ready line at startup with two invalid status replies per half. The model rejects any further reads before the radio restarts at 310 ms on the left and 510 ms on the right. Both halves start on cable. The left holds Ctrl from 2,740 to 3,000 ms and the right holds P from 2,770 to 2,970 ms. At 2,800 ms the model removes the left cable, the right cable or both. The host checks the complete report sequence including the releases and the next shortcut. This exercises scanner and Neuron logic with simulated radio transport. It does not measure real RF latency.

Twelve additional cases check releases during that transition. After unplugging at 2,800 ms, the model releases Ctrl on the detached left half at 2,830 ms, P on the detached right half at 2,805 ms, or both at those times. With a cable still attached the other key stays down until after the transition. The host saw Ctrl release after 4 ms and P release after 5 to 7 ms in the nine single release and combined release runs. The 49 ms interval ends when the cable registration clears and RF is connected. Input can arrive earlier because the [selector](../crates/usb-composite/src/rf.rs) uses connector signals while registration expires.

The other three runs remove both cables and hold Ctrl until 3,000 ms. P comes up at 2,805 ms, goes down again at 2,820 ms and comes up at 2,840 ms. The [report check](../firmware/dygma/defy/rp2040/src/board/tests/usb/mixed.rs) requires every transition in order within 20 ms, no extra reports and a fresh Ctrl+P at 3,100 ms.

Twelve further cases drop the first RF release. Previously a P release and second press could disappear while the old cable registration was still active. The Neuron now accepts the handover when the physical cable goes away. It retains the held keys until the cable registration expires and then reconciles the release history. The simulated releases arrived in 7 to 20 ms against a 25 ms limit. On the slowest run two ordered USB reports shared a timestamp. These are simulated timings.

The [combined test entry](../firmware/dygma/defy/rp2040/layout/monitor.rs) reads the four byte RF pairing address from the [stock sector](#rf-startup-and-pairing) at `0x101ff000`. The emulator maps this sector read only. The bus model checks the exact little endian bytes sent with command `0219`, using `0x12345678` in ordinary runs and `0xa12b34cd` after a cold timeout. With a zero or erased address the scanner skips radio setup and reports the first wired snapshot after 4,498 simulated microseconds. Each hand still reports a press and release. The RF only entry continues to require a valid pairing.

Three paired replays start with zero on the left and an erased sector on the right. They remove both cables at 450 ms and reconnect at 900 ms. At 2,350 ms the simulated Neuron sends command 50 with `0x8ac81234`. Both scanners type over cable and make no radio transfers until cable removal at 2,800 ms. They check the chip identity, send the new address and open one pipe each. The Neuron records RF ownership at 2,849 ms. All 36 USB reports arrive in order. The new address remains in RAM only. The automatic driver also handles a replacement while the old radio is running.

Three [address replacement cases](../firmware/dygma/defy/rp2040/src/board/tests/usb/arm.rs) start with `0x12345678`, attach both cables at 2,400 ms and request `0x8ac81234` at 2,550 ms. The left holds Ctrl from 2,740 to 3,000 ms and the right holds P from 2,770 to 2,970 ms. Both disconnect at 2,800 ms. Each radio disables once before selecting the new address and reopening. The right rejects two role requests as busy first. All 48 keyboard reports, including the two held releases per run, arrived within 20 simulated milliseconds of their respective key transitions.

Initially the [Neuron](../crates/usb-composite/src/rf.rs) waited for a 100 ms probe timeout while the returning scanner was asking for a handshake. The USB releases arrived early at 2,849 ms. During the interval between cable removal and deregistration the simulated Neuron now responds to an empty probe from the expected side while waiting for the old reply. Both sides registered over RF at 2,849 ms. The scanner also uses the same handling for delayed radio events during manual and automatic reconfiguration. The replay checks the actual SPI address and command order. The model routes packets by pipe and cannot establish isolation between physical receivers.

The radio chip also has its own six byte identity. Each scanner remembers the first valid six byte reply to its own identity query in RAM. Zero, erased, malformed and unsolicited replies cannot establish the identity. The value survives a subsequent setup timeout and coprocessor restart. The scanner refuses a different identity until the scanner itself restarts. This is a continuity check within one boot. It does not authenticate the chip or identify the Neuron. The paired simulation uses distinct identities on the two hands. The [stock reply test](../firmware/dygma/defy/rp2040/layout/rf_replies.py) sets each of 64 bits individually across the two words starting at `0x100000a4`. Command `0004` returns the first six bytes in memory order. The upper two bytes do not appear in the reply.

In three additional [paired ARM cases](../firmware/dygma/defy/rp2040/src/board/tests/usb/arm.rs) the first radio request on both sides times out. Both halves register by cable at 213 ms. At 2,200 ms each radio restarts with an all zero identity. Both remain on cable with no RF pipe opened. A second restart at 2,655 ms supplies a valid identity while Ctrl is held. On cable removal at 2,800 ms the controller records RF ownership at 2,849 ms. Each side opens its pipe once. All three shortcuts in each case arrive in order.

The [board test](../firmware/dygma/defy/rp2040/src/board/tests/shared/pairing/sleep/wireless.rs) injects the radio application startup event 100, 300 and 500 ms after scanner startup, plus one microsecond before, at and one microsecond after the 200 ms deadline. Both hands open their assigned pipe in all six cases without rebooting. This assumes a valid stored address, a delivered startup event and subsequent valid replies. It does not establish the installed radio version or the actual timing.

The earlier mixed image contains 35,932 code bytes and occupies 40,704 bytes. SHA256 is `ab6a66534e1525ff69de09aa82252c224c2923acfc8d3303f8a20c879f69d6f3`. Stack records total 15,392 bytes. It passed the 24 cold cable cases, as did the revised [dock image](connection.md#docked-bluetooth-replay). Neither replaces the existing recovery package.

The earlier pinned scratch image contains 35,912 code bytes and occupies 40,704 bytes of the 40,960 byte test span after packaging. SHA256 is `5423961fb364f0fa5436393eb0831e5a253e4df4f960e15e6762d6bf381304f1`. Stack records total 15,384 of 16,384 bytes. The live updater still accepts only four pages. Physical RF, cable sensing and power consumption remain untested.

### Radio reply faults

The [ARM replay](../firmware/dygma/defy/rp2040/layout/monitor.py) reproduced a stop at 9,100 µs when the radio claimed a two byte response including the header. A bad frame marker stopped the scanner at 9,105 µs. During initial discovery the mixed and dock builds now let the existing deadline handle rejected replies. A failed SPI transfer still releases the select, resets the peripheral and propagates the error. Normal RF traffic retains strict error handling.

Each image ran 66 cold starts across both hands. The replay injected ten faults at each of three setup reads and covered a silent radio and two missing pairing values. Malformed replies produced the first wired snapshot after 213,498 simulated microseconds. Every case reported exactly one press and release, each within 6 ms of the injected transition, with no battery events. This checks software behaviour only. It cannot establish electrical isolation or radio supply limits.

## Evidence

Offsets below are file offsets in the [2.6.0 wireless scanner](https://github.com/Dygmalab/Firmware-release/blob/main/Defy/Wireless%20Neuron/2.6.0/keyscanner.bin), SHA256 `ce6512eb2eea0f8669357e074ebb335ee3dc1698445ce0db55a467012924f25d`. See [stock half analysis](stock-half.md) for the layout. The recovered interface is between processors. The available scanner sources do not identify charger pins, a gauge model or a safe charge current.

The service at `f090` schedules three requests once a second. The request queue at `13a94` dispatches them using the table at `21930`. All three requests use empty payloads. The parser at `1f0c` and table at `20558` establish payload sizes. The dispatcher at `1310c` checks outstanding requests for replies and dispatches events independently. Its two tables are at `217c4` and `21858`. The application callback at `15178` uses the table at `31924`.

| Reading | Builder | Request | Reply | Event | Payload | Callback |
| --- | --- | --- | --- | --- | --- | --- |
| Mode | `2c0c` | `0025` | `8025` | `4025` | One byte | `151be` |
| Charge status | `2e2c` | `0022` | `8022` | `4022` | One byte | `eb04` |
| Battery voltage | `2c94` | `0021` | `8021` | `4021` | Two bytes, little endian mV | `f948` |

The LED routine at `ca80` shows the level for status 0, animates charging for 1 and displays full for 2. Status 3 and 255 have no corresponding display. Leaving status 1 or 2 clears the voltage history so a fresh reading is needed. The Neuron receives one byte each for charge status (command 41 at `f008`) and percentage (command 40 at `edac`). Repeated status reports matter because the [Neuron filter](../crates/dygma-split-link/src/battery.rs) counts matching samples.

## Conversion and timing

The scanner ignores measurements at or below 2700 mV, caps readings at 4155 mV and seeds 60 slots with the first reading. The filter at `f6cc` selects the most frequent voltage. Our rolling counts use fixed storage and two bounded passes. A tie uses the first matching slot. Stock tie order depends on its hash table.

The percentage routine at `e868` searches a logarithmic curve, then `f1ac` converts the result to a percentage. For percentage `p`, the corresponding voltage in volts is

```text
t = 19.78 * (1 - p / 100)
V = (100 + 0.21 * log10(0.1 * (20 - t)) - 98.4) / 0.4163332
```

The firmware uses integer thresholds rounded up to the next millivolt for percentages 2 through 100. The host test checks every integer voltage from 2701 to 4155 against the inverse using the original coefficient precision. The minimum is 1%. We saturate at 100% from 3995 mV upwards. Stock substitutes 3.994 V above 3995 mV, which can report 99% at a higher voltage. Mode byte 1 selects the extra stepped conversion at `eb48`. Other known mode bytes 2, 3 and 255 use the unadjusted percentage. No mode is inferred from a cable or a pin.

Use `wake_in_ms(now_ms)` to schedule the next request or timeout. Each unsolicited reading suppresses its corresponding request in the next one second cycle. With all three readings arriving as events, the monitor sends no queries. Call `request(now_ms)` when the transport can send. A missing reply allows the next request after 200 ms. Call `accept` only on complete frames with a valid CRC. An event can update a value without completing a pending request. A missing reading expires after three sample periods as `request` advances. These timeouts are local policy. There is no transaction number to distinguish a reply delayed a full cycle. Reset the monitor on a coprocessor restart.

A valid event for a measurement already being requested takes precedence over the corresponding reply. The monitor still validates the reply and completes the request. It keeps the event for the next sampling cycle, so losing a race with an earlier query does not force another one. An event for a different measurement leaves the pending read alone, except when a change of power source invalidates voltage. The [ARM replay](../firmware/dygma/defy/rp2040/layout/monitor.py) injected old mode, charge and voltage replies after new events, both together and with the voltage reply delayed by 75 ms. Both hands delivered 64% and discharging with a simulated 3,900 mV event, including a key press and release. The [host tests](../firmware/dygma/defy/rp2040/src/power.rs) verify all 100 stepped percentages after switching to a smaller table. This policy cannot order messages outside a pending query.


Run `cargo test --locked --release -p defy-half power` in the Nix shell. The tests cover synthetic replies, unsolicited events, stale and malformed input, timer wrap, charge transitions, filtering and conversion. They do not exercise the coprocessor or charger. Next, compare the three request and response pairs against traffic from stock halves, confirm status transitions and characterise independent charging and shutdown behaviour before enabling battery operation.

## Application frames and radio

The [Rust framing code](../firmware/dygma/defy/rp2040/src/coprocessor.rs) handles a stream of `DS` frames. Each has a little endian command and total length, up to 64 payload bytes, and a little endian CRC16 over the header and payload with polynomial `0x1021` and initial value zero. See stock offsets `1f0c`, `3ae0`, `20558` and `207b8`. A data ready event can supply part of a frame or several. The application startup sequence waits for a valid reply to each of three queries. It retains the two data replies without interpreting them. It has no loader commands and cannot update the coprocessor.

The stock pipe selection at `15948` and table at `20780` distinguish the hands. Pipe 1 sends command `0017` and reads with `001f` followed by `801f`. Pipe 2 sends `0018` and reads with `0211` followed by `8211`. The inner `DP` packets use the [shared radio protocol](../crates/dygma-protocol/src/rf.rs), with device 3 on the left, 4 on the right and 6 for the Neuron. See `27f8`, `2958` and `153c8`. The [ARM replay](../firmware/dygma/defy/rp2040/layout/replay.py) executes the stock builders with a simulated memory copy routine. Ten reference frames match Rust byte for byte, covering application startup, the three readings, a read request and a key report on each pipe. The inner key reports are test inputs. The stock builder supplies the outer frames.

### RF startup and pairing

The [stock Neuron handler](https://github.com/Dygmalab/NeuronWirelessLibs/blob/10edd2a74eda112bb76fdafa1a11aa5d4a3a0136/RF_manager/Radio_manager.cpp#L122-L136) broadcasts command 50 with a four byte little endian address. The [callback registration](history/focus-hardware.md#spi-and-half-evidence) maps it to scanner offset `14c44`. The scanner ignores zero. A changed address updates the RAM copy, sets a dirty flag and calls `b588`. A repeat still queues the radio command without another erase.

The [ARM replay](../firmware/dygma/defy/rp2040/layout/replay.py) runs the stock settings initialisation at `154e4`, including `b524` and `157cc`, with allocation, timer and flash services simulated. It reads four bytes at XIP address `101ff000`. With a synthetic address change, the stock code requested one erase at this address and a four byte write. Reinitialising the settings from the simulated sector recovered the new address. The published loader includes this sector in its available capacity. The [Rust restore rehearsal](../crates/defy-half-loader/src/lib.rs) rejects a rounded erase span crossing into flash offset `1ff000` before the first erase. The existing stock application capture excludes this sector.

For the stock scanner role at `200015be` equal to 1, the replay delivers `8005` to `1310c` with callback `15178` and runs the request queue at `13a94`. It supplies the side, a simulated SPI queue and clock, and skips the unrelated identity notification. Both hands produce the same sequence up to pipe selection.

| Command in hex | Payload in hex | Purpose |
| --- | --- | --- |
| `0013` | `02` | Select the radio role |
| `0217` | `08` | Set the stock power code |
| `0219` | `78 56 34 12` | Use the test address `12345678` |
| `0011` | Empty | Enable the radio |
| `0015` | `01` left or `02` right | Open the physical pipe |

Each step waits for `8002`. Status 2 left each request pending and status 0 advanced to the next step. An open pipe still needs a separate `4012` connection event. A [busy role on scanner restart](#scanner-restart-with-the-radio-still-running) triggers one controlled stop. Other rejections, timeouts and processor restarts during initial setup end the attempt. A [restart during use](#restarting-the-radio-during-use) has a separate recovery path. The [shared tests](../firmware/dygma/defy/tests/radio_startup.rs) check all eight outbound frames including CRC. The power code is a compatibility fixture. Its use on a board remains unverified.

The [gateway](../crates/dygma-rf-gateway/src/radio.rs) retains the address accepted during startup. In the host model and RF replay builds, an explicit `Bridge::request_rf_pairing` queues it only when both cables and both handshakes are present. Losing a connection cancels outstanding delivery. The request has no receipt, so a partial delivery can leave the hands with different addresses. Discovery, backups and reconnects never request pairing. A half can use four bytes supplied by the board through `Half::with_stored_address`. Rust treats zero and erased bytes as unpaired and accepts address changes only over cable, in RAM. It does not read or write physical pairing storage.

### Pairing storage rehearsal

The [stock ARM replay](../firmware/dygma/defy/rp2040/layout/replay.py) started both scanner roles with zero through four address bytes programmed at `101ff000` and the remaining bytes erased. The boot variable contained the literal word even for partial writes. This checks initialisation only. The published loader's read handler returned all 16 distinct simulated pages of this sector. The [physical survey](#read-only-pairing-survey) checks the address and remaining space separately.

The [portable storage model](../firmware/dygma/defy/rp2040/src/pairing.rs) reserves the first 256 bytes for stock. It proposes one fresh page per changed address after cabled delivery. The tag, original stock word and replacement each have an inverted copy. A partial program can only clear a subset of the intended bits in this model. Each bit pair must have exactly one cleared bit to count as complete. A torn page consumes space. Incompatible data or a full sector stops further updates. There is no erase operation. Stock would still read the original word and a stock pairing change would erase these records.

The [cable tests](../firmware/dygma/defy/rp2040/tests/wired/pairing.rs) cut power before each of 96 bit changes in both orders on each side, with erased, zero, populated and previously updated storage. All 1,536 cases retained the previous state and accepted a retry. After one side completed, repeating the cable request updated only the missing side. The tests also filled all 15 pages. These checks exclude real flash behaviour during power loss. The optional `pairing-store` feature provides a board interface for reading a sector at startup and programming one page at an idle cable boundary. It checks the stock word, new page and selected address afterwards. Failed writes need another explicit pairing request. Both hands passed 100 simulated interrupted programs and readback checks. The combined preview reads the stock word and keeps changes in RAM. It has no physical writer. Verify sector ownership and flash behaviour before reserving any page.

### Read only pairing survey

The [KeyHoarder variant](neuron-flash.md#keyhoarder-pairing-survey) checks the wired scanner seal instead of the stock one. Both use the same read protocol.

The [desktop capture tool](../tools/neuron-inspect/src/capture.rs) accepts `--survey-pairing` with the dedicated [Neuron capture diagnostic](defy-halves.md#usb-stock-capture). The standard keyboard, recovery service and stock Neuron do not provide this command. Installing the diagnostic would change the Neuron firmware. The survey briefly interrupts typing by resetting both scanners before and after each side. Keep both halves cabled with the battery switches off.

After the normal capture handshake the desktop sends `DFY?RF26` instead of starting a backup. The stock [reader](../crates/defy-half-loader/src/backup/pairing.rs) requires the published loader geometry and stock 2.6.0 seal on each side. It requests 16 fixed blocks of 256 bytes at flash offset `1ff000`, twice each. An incomplete transfer, differing bytes or a failed reset ends the check without a report. No erase or program command is available. The eight byte reply contains a prefix, version, flags and their inverse. The flags indicate nonzero, nonerased address words, agreement between two present words and whether the remaining 4,092 bytes on each half are all `ff`. No address or raw page is sent over USB.

Version 2 adds two flags for agreement with the Neuron, bit 5 for left and bit 6 for right. The KeyHoarder diagnostic computes the comparison locally without starting the radio. The desktop reports the comparison as unavailable for version 1. A missing address cannot match. A zero or erased gateway word aborts the survey.

The 2.6.0 gateway function at `0x273a0` reads `FICR.DEVICEADDR[0]` at `0x100000a4`. It flips the two highest bits when the high byte is `55` or `aa`. Emulating the original instructions and testing the Rust implementation gave the same transformation for all 256 prefixes with low bytes `000000`, `123456` and `ffffff`, before rejecting reserved words. This checks the suggested address used by the [gateway](../crates/dygma-rf-gateway/src/radio.rs). Actual RF reception still needs a separate test.

The [simulation](../firmware/dygma/defy/neuron-wireless/tests/capture/pairing.rs) covers the two addresses separately, occupied tails, wrong loader fields, seal changes, a stuck reset and faults on each of 64 transfers. Two matching reads cannot establish that an address works over RF or that the apparently blank space is available to write.

**Physical survey, 23 December 2026.** The KeyHoarder diagnostic read each of the 16 blocks twice on each wired half. Both address words were present and equal. All 4,092 remaining bytes per side read as `ff`. No scanner erase or program command was sent. The report did not include either address or compare it with the Neuron gateway. No over the air packets were tested.

**Gateway comparison, 23 December 2026.** The second survey on the same Defy used version 2 (`55225360`). Both halves individually matched the factory derived Neuron address and each other. Both tails remained blank. This unit can proceed to discovery using the existing words without rewriting pairing storage. The survey ran over cables and did not test the radio or battery supply.

### Coprocessor SPI

The scanner uses the same [SPI transaction types](stock-half.md#transactions) on its second chip select. At `15624` the call to `1f04` sets the transfer payload limit to 72 bytes. The stock dispatcher at `12dbc` wraps the test address frame in `0e 03`, confirms the write with status `83`, then checks for replies. With the modelled ready input low it remained idle. A high input selected a status read. Status `85` prompted `02 02` and a variable length reply. The replay supplies bus responses and completion signals. It checks that the scanner strips both header bytes from the reply.

The [Rust SPI link](../firmware/dygma/defy/rp2040/src/coprocessor/spi.rs) starts on queued output or a ready notification. Each transfer completion selects the next operation. Keep chip select asserted from a header through its body only. A second notification during a read schedules one more check. A busy link waits for a signal or an explicit retry. An uncertain write is never repeated automatically. Before sleeping, `Link::prepare_wait` asks the caller to arm the interrupt, sample the level and consume any latched rising edge. An initial high or a short pulse starts work. The same high level cannot restart a busy transaction indefinitely. The tests supply these inputs.

### Shared SPI scheduling

The [bus driver](../firmware/dygma/defy/rp2040/src/board/shared.rs) builds in register tests and with `shared-spi`. The wired lab omits it. The wired builds drive GPIO 18 high to deselect the coprocessor before enabling the SPI clock. They leave GPIO 24 alone. The [tests](../firmware/dygma/defy/rp2040/src/board/tests/shared.rs) supply chip select responses and ready signals. Both hands finish eight commands through the simulated FIFO and wait for the pipe event. The wired path can process battery events while the Neuron sends layer changes.

The optional `Board::run_monitored` bench entry keeps the wired matrix active while checking the application with empty commands 1, 4 and 5. It requires the caller to supply measured startup and response intervals. Only after all three replies does it enable battery queries. A startup timeout or coprocessor restart stops monitoring until the scanner restarts. It does not select an RF role, configure charging or enter the loader. The normal scanner image still uses `run_wired`.

When a running RF half returns to cable, the same monitor keeps filling gaps between battery events. If the bus blocks, the existing scheduler ages the readings without sending retries. The scanner clears stale local values after three missed sampling periods. KeyHoarder sends byte `fe` on command 40 or 41 when the corresponding reading expires. The Neuron clears that field immediately. Fresh charge states must pass the usual filter again. The internal stock fallback of 100 after disconnect is excluded from HID until a new level arrives. This extension requires matching firmware on both ends. [Register tests](../firmware/dygma/defy/rp2040/src/board/tests/shared/pairing/sleep/wireless.rs) cover both hands returning to RF, a blocked query resuming on a ready pulse and idle RF with a blocked bus.

The final `8002` can share an SPI transfer with `4012` and `4011`. The startup handler previously rejected these events before the caller could switch to the live adapter. It now passes events to that adapter as soon as the last command succeeds. The register test splits the two events at each of 19 byte boundaries on both hands and checks that exactly one read follows. Battery events during startup preserve the deadline. A coprocessor restart clears cached battery readings.

An active transaction owns the bus until completion or timeout. LED DMA finishes before the next selection. The Neuron uses mode 1. The radio coprocessor and LEDs use mode 0. The driver sets the phase before each chip select. The coprocessor can use the gap while the Neuron rearms. Its header and body retain one selection. Each part has the wired FIFO deadline of 100 µs plus 10 µs per byte. A timeout releases chip select, discards the uncertain transaction and resets SPI. A malformed header releases chip select without clocking a body.

Under contention a battery report or a full 72 byte read delayed a simulated layer change by up to 1,900 µs after debounce. The scheduler now defers new coprocessor transfers and battery reports when a key is due to settle within 2 ms. A key report takes priority once the switch settles. Neither rule interrupts a transfer already underway.

The test injects a full status burst every 5 ms on both halves and varies the start across 100 offsets at 50 µs intervals. It includes a 120 µs Neuron rearm, 900 µs of USB work per millisecond, a right hand layer press and release, PWM updates, underglow and timer wrap. The worst delay from the end of debounce to the Neuron layer change was **900 µs**. Both status reports reached the Neuron and both halves repainted. This excludes the 4 ms wired debounce and time to visible light. Actual board timing and sustained contention remain unmeasured.

### Cable to RF handover

The original [USB simulation](../firmware/dygma/defy/neuron-wireless/tests/usb/rf/scanners.rs) called `poll_usb`, which assumes both cables are absent. Running the full selector with `Pair::step` exposed a second Ctrl+P when the cable timed out before RF could join. In the wireless board model with `Release::LatchedLoss`, the selector now maps the hands to their actual sockets. An unplug signal allows the RF handshake to start during the 50 ms cable timeout. The previous keys remain down across a successful early handover. This assumes the two connector signals follow socket order.

If the cable expires first, the Neuron releases the disconnected hand immediately. The scanner includes the positions still held from the last cable transfer in its [RF handover](#repeated-presses-after-lost-releases). The Neuron applies the mask only in guarded mode after the cable expires. Each debounced release clears its own bit, so a fresh press works independently of other held keys. Neither loader changes.

During startup call `RadioStartup::track_held` once per millisecond until it returns false. After startup, `Radio::advance` continues sampling held keys even before the link comes up. A release and second press that occur entirely without matrix samples cannot be distinguished from one continuous hold.

Tests use reversed sockets, immediate and delayed RF, a single remaining cable on either side, a release and new press during the gap and a fresh Ctrl+P after handover. They check USB reports, including the release at cable expiry. Physical connector sensing, RF discovery, pin isolation and interrupts still need verification.

### Returning to an enabled radio

The [stock scanner replay](../firmware/dygma/defy/rp2040/layout/replay.py) opens the pipe, delivers `4012` and exercises the cable callback at file offset `1610c`, registered at `162c8`. The replay runs the SPI state machine at `12dbc` with a synthetic link, empty queues, successful SPI transfers and controlled timer expiry. The wired configuration at `1628c..162d2` selects GPIO 21, disables the separate ready input and supplies timer values of 100 and 1,000. The replay does not establish their physical duration.

For each hand the replay tests all 256 second bytes with a leading length of two in initial state 2 and retry state 13. Both paths accept `01` through `fe` and reject `00` and `ff`. State 13 waits for timer expiry. The successful paths at `13050` and `12388` invoke the registered callback with event 1. This only identifies a candidate connection. The [Rust scanner](../firmware/dygma/defy/rp2040/src/lib.rs) checks for length two and a known status of `80`, `82`, `83` or `85` before its protocol handshake.

The [stock cable replay](../firmware/dygma/defy/rp2040/layout/replay.py) now injects command 1 before preselecting the destination role. For each hand it starts with the link active and the role and relay flag set to either normal or docked. It supplies device IDs 5, 7, 8, 9 and 10 through the simulated receive ring. All 20 cases passed against the stock 2.6.0 binary.

* From normal operation, device 8 selected role 2, set the relay flag and returned message 4. Devices 9 and 10 also requested a restart but did not select role 2. Devices 5 and 7 left the role unchanged.
* From role 2, devices 8, 9 and 10 returned message 1 without restarting. Devices 5 and 7 restored role 1 and cleared the relay flag.
* On each transition `16128` cleared the link flag and requested stage `01 04`. The command queue at `13a94` contained `4453030008002485`. The replay models controller state and the queue only. It does not observe the coprocessor restarting or establish a working remote link. The [dock replay](connection.md#docked-bluetooth-replay) retries device 8 after 100 ms if the initial probe goes unanswered.

The [stock replay](../firmware/dygma/defy/rp2040/layout/replay.py) verifies separate SPI handles. GPIO 21 cable setup at `1628c` uses `20002e5c`, also read by `16128`. GPIO 18 radio setup at `15624`, the radio task at `153a4` and the reset path at `15218` use `20002e50`. The earlier replay pointed the radio reset at the simulated cable. That caused the apparent cable loss and second reset. With separate handles, command 3 resets the radio SPI state and preserves the cable and requested role.

| Initial role and probe | Payload of command 0013 | Pipe opened by 0015 | Read after 4012 and 4011 |
| --- | --- | --- | --- |
| Docked, device 5 | 02 | Local | Left 001f, right 0211 |
| Normal, device 8 | 01 | Opposite | Left reads 0211, right reads 001f |

The internal role byte and the command payload use opposite numbering. Both changes on each hand completed all eight startup frames with pending and successful replies and a synthetic address. No second probe was needed.

The replay executes the consecutive cable and radio calls at `1073e..10746` for both dock orientations. The local scanner sends commands 1 and 2 as device 9 or 10. Matching replies set `2000b6f2` only after command 2. The radio task queues `44500106006b`. A simulated remote command 2 delivered through the selected read ring sets `2000b6eb` and forwards command 2 with the opposite SPI device ID. The next radio turn queues `445002060051` without waiting for a further Neuron reply. Both state pairs end at `01 04`.

All six schedules retained both connections and queued no further reset. They delayed the data event by zero, one or eight task turns after the local handshake and continued for eight idle turns after confirmation. The radio SPI transport, queue admission, link events and timers are simulated. These turns do not measure wall time.

The [reply replay](../firmware/dygma/defy/rp2040/layout/replay.py) supplies decoded `801f` or `8211` events to `1310c` with a synthetic source ring and the selected pipe. Stock copies the inner packet into the receive ring. With relay mode and the flag at `2000b6f2` set, `14fa0` routes valid key presses and releases through `16218`. The packet at `1624a` uses device 9 for pipe 1 or 10 for pipe 2 with a new checksum. Neither ordinary operation, a cleared flag nor a bad checksum produced a forwarded packet in 16 cases.

For lighting, the replay supplies local device IDs and a command 21 SPI slot with 24 test bytes. With the link and `2000b6eb` set, `15f44` routes remote and broadcast packets through `1545c` to the simulated queue at `56fc`. Both hands produced `445015061845` followed by bytes 0 to 23 and padding. Local destinations and a cleared flag produced no radio writes. These 12 cases end at queue admission. The forwarding cases set the flags separately to isolate their effects.

The replay supplies a wired probe to `15c80`, requests a status read and returns `02 ff` in state 9. Before timeout the cable remains connected. After timeout the driver enters state 13 and invokes event 2 at `12856`. The branch at `1605e` checks the enabled byte at `20001ffe` and the relay flag at `2000b6f0`. The replay sets these flags and the link state, supplies empty disconnect listeners and simulates SPI, timer and indicator services.

* Both hands retained an enabled radio for senders 5 and 7, whether or not the pipe was connected. In all eight cases the next service call at `16128` left the command queue idle and preserved the link flag. The Rust cable decoder still takes sender 5 only.
* With RF disabled or the relay flag set for sender 8, all four cases queued command `0003` with frame `4453030008002485`. The [coprocessor replay](../firmware/dygma/defy/rp2040/layout/rf_replies.py) follows that command through `22d28` to `21da0`. It stops immediately after the write of `05fa0004` to the simulated reset register at `e000ed0c`. No acknowledgement was queued before reset. The Rust handover does not send this command.
* Before driver startup, command `0219` accepted address `12345678`. The replay runs the stock initialisation instructions with simulated hardware services and placeholder callbacks. The driver at `20003dbc` sets its active byte at offset `15` during startup at `2e68e`. A new address `aabbccdd` then returned `010b` and left both the copy at `20003dac` and the simulated register at `40001520` unchanged.
* Disable command `0012` returned `0102` in states 0, 1 and 3. Only state 2 at `20003880` acknowledged success and moved to 3. With an active role at `2000388c`, the loop at `26138` stayed in 3 and `0219` still returned `010b`. The next service pass requested a driver stop through `26e66` and `2d2d0`.

The replay starts with an active role and calls the driver at `2eb60` with clock and radio services simulated. It clears the driver byte at `2de02` and queues internal event 5. The role stays registered until the interrupt handler at `27594` drains the queue through the callback at `2d6dc`. This clears the flags at `20003871..20003872`. The next two passes through `26138` remove the role and return to idle. No completion frame appeared on the scanner link in these passes. Role selection `0013` returned `0104` before the driver ran, while its callback was pending and after the role was removed but before idle. Only after idle did role selection, power and address all succeed. The replay supplies the interrupt timing. It cannot measure the delay on hardware.

On both hands the stock scanner handler at `14c44` wrote the new address to simulated flash and queued `445319020c00ddccbbaab5e5`. Injecting status `010b` in reply `8002` left the new address in flash and the enabled flag set. Eight passes through `13a94` produced no retry. This test uses simulated erase and write operations and does not establish what happens later. The Rust startup sequence stops on `010b`.

Keep the same [Radio](../firmware/dygma/defy/rp2040/src/radio.rs) and SPI link across a normal cable session. Use `Radio::cable()` to drive the wired half and keep passing coprocessor frames to `Radio::receive`. The cable owns matrix sampling and lighting. The radio drops partial packets and queued keys, retains outstanding notifications and accepts battery events. An interrupted exchange uses the [existing reply check](#delayed-radio-replies). Once the cable detaches, `Radio::resume` waits for a fresh Neuron handshake without repeating radio setup. If the pipe went down it first needs a link event.

A different pairing address prevents resuming the old connection. Once the cable detaches, `Radio::reconfigure` consumes the parked adapter. Keep the SPI decoder. The three startup queries separate outstanding replies from the disable command. The device identity must match. After disable succeeds, only a busy role response (`0104` to `0013`) schedules another selection attempt. The first delay is 1 ms and each subsequent delay doubles up to the remaining request timeout. All attempts share one deadline starting at the disable acknowledgement. These are Rust timing choices. An uncertain write is never repeated. A successful selection continues the normal sequence from `0217`. A confirmed coprocessor restart instead needs normal startup.

The session selects an entry by half, operation and scanner package SHA256. The host cannot supply page hashes or an erase length. Unknown or duplicate requests stop before reset. During stock recovery the scanner read checks the suffix and compares each page in the requested region against stock. The Neuron offers the smallest approved prefix containing every changed page, never a larger one. The host must confirm that exact selection before the simulated bus permits writes. Already matching stock stops without erasing. The normal installer has no access to this protocol.

The [USB tests](../firmware/dygma/defy/neuron-wireless/tests/usb/rf/scanners.rs) cover the new address on both hands with and without an injected restart. They check the SPI frames and a fresh Ctrl+P. The simulated gateway delivers packets by pipe and does not test physical address matching. Rust retains the new pairing in RAM only.

The USB model also holds Ctrl+P through three complete cable round trips with one press and release per key. It returns each hand to cable during a pending read with the pipe continuously up or lost before or after the wired handshake. The [SPI test](../firmware/dygma/defy/rp2040/src/board/tests/shared.rs) switches at all 51 boundaries of a 50 byte stream on each side, keeping the decoder alive across an old probe reply, disconnect, battery event, reconnect and new data notification. Only the fresh probe gets an answer.

### Cable return during a pairing change

The [shared bus driver](../firmware/dygma/defy/rp2040/src/board.rs) can now run the cable with a plain half, a radio in setup or an open radio. If a cable returns during shutdown, use `RadioStartup::cable` and continue processing coprocessor replies. The cable owns the matrix and lighting immediately. While parked, `track_held` does no extra scanning. If the cable drops before setup completes, call `RadioStartup::resume` after the wired transaction ends and track held keys again. If setup completes first, the returned radio remains parked until `Radio::resume` succeeds.

The latest pairing received over cable replaces the target until the SPI link accepts `0219` for transmission. Once queued, its address stays fixed. If a different address arrives later, resume returns `UnexpectedDevice` and the caller must reconfigure after detaching. The old connection cannot send keys.

Use `Link::advance_startup` for the shared SPI path. The link records the remaining time when accepting a command. The driver calls `expire_queued` before asserting chip select. A late ready signal used to request a write (`02 01`) for an expired role selection. Now the driver cancels that command before requesting the write and can read the pending battery report (`02 02`). A write already requested continues through its grant and transfer. A busy response permits cancellation before the next request. A confirmed restart after timeout clears battery state and requires a new startup.

The [register tests](../firmware/dygma/defy/rp2040/src/board/tests/shared/pairing.rs) split the ten byte disable reply at all 11 boundaries. Both hands reconnect in each trial and each takes a turn holding the layer key. All 22 trials produced one layer press and release, correct PWM on both hands, no missed cable transfers and the expected address on the wire. The model supplies the initial change and the Neuron sends a second address over the simulated cables. Separate tests cover unplugging during shutdown, both busy responses and a late restart. The [SPI tests](../firmware/dygma/defy/rp2040/src/coprocessor/spi.rs) check expiry at six transfer stages across timer wrap. The wired lab still omits RF. These checks do not measure physical timing or verify pairing storage.

### Missing disable acknowledgement

The [2.6.0 coprocessor replay](../firmware/dygma/defy/rp2040/layout/rf_replies.py) exercises all 257 free byte counts at two positions in the reply queue. With fewer than ten bytes free, `0012` still moved the radio from state 2 to state 3 but queued no acknowledgement. Where both replies fit, the disable status always preceded the response to `0004`. With 10 to 13 bytes left after the disable reply, the identity query returned status 1 instead of the 14 byte identity frame. After draining the queue, the identity response preceded the busy role response in all 514 cases.

On a disable timeout the scanner requests the six byte identity once. It ignores delayed status frames while waiting for that distinct reply. A match establishes reply order. The scanner still needs successful role selection to confirm readiness. The identity check and any busy role retries share one further timeout measured from the original deadline. Neither a late wake nor a busy reply extends it. A failed check leaves RF closed. The scanner never repeats the disable write. Both simulated hands completed setup with the status missing, delayed or replaced by a queue error. Hardware queue timing remains unverified.

### RF events and recovery

The 2.6.0 scanner dispatches decoded events at `1310c` and calls the application at `15178`. The ARM replay seeds empty pipe buffers and a registered callback, and skips three helper calls during teardown. It checks both hands against the following paths.

| Event | Payload | Observed in stock replay |
| --- | --- | --- |
| `4012` | Pipe number | Callback `0e` sets the link flag at `2000b6ee`. |
| `4011` | Pipe number | `14474` flags the pipe. `14480` selects it for a read and clears the flag. |
| `4013` | Pipe number | Callback `0f` clears the link flag through `150a8`. |
| `4001` | Empty | `131fe` clears the pipes and schedules application startup again. |

The embedded coprocessor application builds those events at file offsets `26910`, `267ee` (command loaded at `2657a`), `2688e` and `273f4`. A data notification is distinct from GPIO 24 signalling traffic on the shared bus.

The [radio adapter](../firmware/dygma/defy/rp2040/src/radio.rs) requires an idle wired link and waits for the selected pipe to come up. A data notification starts a read. Multiple notifications before a read collapse into one. Another notification during a read schedules one follow up. The adapter retains incomplete packets across reads. Even after a full 64 byte reply, a partial packet or an empty read, it waits for a notification before reading again. The timeout starts only once the transport accepts the request. The board supplies the timeout and calls `advance` at each wake before passing in decoded frames.

### Delayed radio replies

RF replies have no transaction number. In a simulated reconnect, an old probe arrived during a fresh read and triggered an unwanted connection acknowledgement. The adapter sends one application status query `0001` when a pipe reopens after an interrupted request. It discards old read replies and write acknowledgements while waiting for `8001 01`. Repeated disconnects reuse the pending query. A clean connection and normal typing require no extra exchange.

The [stock reply replay](../firmware/dygma/defy/rp2040/layout/rf_replies.py) executes the 2.6.0 coprocessor dispatcher at file offset `25114`, called from `26de0`. Reads at `25248`, writes at `25214` and status at `253ea` share an output queue. In 5,140 cases the queue contained each read or write acknowledgement before the next status reply, including successful and busy writes. The replay checked the complete frames and checksums at all 257 starting positions in the simulated ring.

A further 6,168 cases varied available space from 0 to 256 bytes. A status reply needed nine free bytes and a write acknowledgement needed ten. A read used eight bytes of framing and up to 64 bytes of data, leaving any remainder for a later read. At eight free bytes the dispatcher returned an empty read even with data pending.

Another 1,028 cases used the stock read handler at `229a8`. The handler cleared the notification flag at `22b12`. After freeing the output queue, the replay ran four passes of the event loop from `26570` to `26852`. The loop queued exactly one new `4011` when bytes remained and none when the input was empty. Both hands behaved this way with 11 and 65 bytes of input at every tested output capacity.

### Unread data on reconnect

The replay runs the stock queue initialisation from `27246` to `2732a`. It creates four descriptors over two 128 byte buffers, each with 127 usable bytes. The test supplies the connected state, queue contents and callback pointers, and simulates no further data arriving over the air. The link callback at `22094` goes through `21ee4` and `21ef0` to the role 2 reset at `2218c` and event handler at `21dc4`.

In 160 cases, both link changes reset the read and write positions and counts in all four queues. A pending data notification stayed set. New data then generated no further notification until a read cleared the flag. The adapter preserves the outstanding read across a pipe change and drops any partial packet. A delayed read reply accounts for the old notification without consuming a new one. A blocked read waits for transport capacity.

With zero or one pass through the simulated event loop between link changes, the coprocessor sent neither `4013` nor `4012`. With two or four passes it sent both. A read during the gap returned `8002` with status `0108`. On this response the adapter clears the partial packet, synchronises once and retries the read once. It retains the key state until a disconnect, a new handshake or another failure. Clearing the session immediately lost the USB release of a held key when the Neuron stayed connected. The [USB test](../firmware/dygma/defy/neuron-wireless/tests/usb/rf/scanners.rs) now verifies this release on either hand.

### Recovery after a missing status reply

If `0001` times out, the adapter sends the distinct startup query `0004` once when the pipe is up. The reply must match all six bytes captured at startup. A late `8001` cannot complete this exchange. The [shared bus test](../firmware/dygma/defy/rp2040/src/board/tests/shared.rs) receives both replies together, reconnects and sends a press and release. A different identity immediately stops traffic at `Pipe::NeedsStartup`. A confirmed [coprocessor restart](#restarting-the-radio-during-use) starts a new exchange on the same SPI link.

If both replies are missing during a read retry on an established session, the scanner sends `0005` once. It initially allows 8 ms for `8005` to match all eight bytes recorded at startup. [Queued traffic](#recovering-when-the-reply-queue-fills) can extend this deadline. A late status, identity or short error cannot complete this query. A different identity or version stops the session. The version alone cannot identify a radio. Normal traffic and disconnected pipes do not need this query.

The stock dispatcher replay checked these three commands in order at all 257 queue positions with 41 available capacities each. The final reply needs 16 bytes. With 10 to 15 bytes left it queued `8002` with status 1 instead. The replay supplies register and memory values and does not measure physical reply times.

If synchronisation times out, the adapter normally enters `Pipe::NeedsStartup`. When a brief outage hides the disconnect and the last confirmed report still holds keys, stopping immediately left Ctrl or P held at the simulated USB host. In that case `Pipe::Releasing` first queues one empty key report. Continue driving `transmit` until the transport accepts it. A disconnect, restart or different identity cancels the queued release. A late matching identity cannot reopen the session. The USB test covers zero through three missing replies on each hand. Delivery of the final release depends on a working uplink.

### Recovering when the reply queue fills

The [stock dispatcher](../firmware/dygma/defy/rp2040/layout/rf_replies.py) cannot queue even the ten byte error with fewer than ten bytes free. After draining the queue in the model, the nine byte application status reply succeeded at all 257 starting positions with zero through 15 bytes initially free. This covers 4,112 cases.

While the version query is outstanding, a queue error, valid data notification, delayed read, status or matching identity indicates traffic. The scanner then allows 24 ms from the original version request for the queue to drain. A valid version still completes synchronisation immediately. If it never arrives, an established pipe with a pending read retry can issue one final `0001` and wait up to 8 ms for `8001 01`. No radio setup runs and the original press is never replayed. Another error cannot extend either deadline. Total silence without evidence of traffic retains the original timeout.

In the slowest [bus model](../firmware/dygma/defy/rp2040/src/board/tests/usb/bus.rs), draining 256 bytes in five byte fragments takes 52 transfers with a 350 microsecond delay each. Sending the last status request at 8 ms let an earlier status at the tail of the queue complete the new request. Waiting before sending avoids this collision in all 192 tested combinations of hand, timing, free space and presence of a stale status. The bus supplies synthetic read frames. A longer delay on hardware could still make replies ambiguous because there are no transaction numbers.

### Key release during synchronisation

When an RF read fails, the [scanner](../firmware/dygma/defy/rp2040/src/radio.rs) normally waits up to 200 ms for each of the first two queries in the test build. A confirmed nonempty key report followed by an empty report at the front of the queue caps each wait at 50 ms while the pipe is up. The cap is measured from the original send time. A held key with no queued release keeps its usual deadline. The [deadline tests](../firmware/dygma/defy/rp2040/tests/radio.rs) cover clock wrap, a late status response during the identity query and a valid reply one millisecond before either deadline. A slower response can now cause an earlier stop when a release is waiting.

In the [USB simulation](../firmware/dygma/defy/rp2040/src/board/tests/usb/restart.rs), the read failed at 550 ms and the switch opened at 565 ms. USB released at 951 ms with immediate bus replies before the change. With two lost replies the release arrived at 651 to 654 ms across both hands and three bus timings. Both 64% readings returned after a dropped battery reply and the next tap arrived once without reopening either pipe. With all three replies lost, USB released at 659 or 660 ms and the test injected a restart at 1,200 ms to restore RF. In a separate run the cable took over at 655 ms while the third query was pending. A wired tap arrived once and released normally. When both radios missed both replies twice, each Ctrl+P produced exactly four USB reports in order and neither pipe reopened.

A battery retry can arrive after the scanner has sent its final release. Moving the initial request to one second only moved the collision. In `NeedsStartup`, a valid `4011` data notification for this half is now ignored. It cannot trigger a read, rearm a deadline or reopen the session. Wrong side and malformed notifications still fail. The [Neuron replay](../firmware/dygma/defy/neuron-wireless/tests/usb/rf/scanners.rs) starts outages at 60, 610 and 1,610 ms and tests both halves with zero through three missing replies.

The [paired ARM replay](../firmware/dygma/defy/rp2040/src/board/tests/usb/arm.rs) runs the packaged mixed scanner on both sides. At 565 ms it fails a read on one half while Ctrl and P are down. P opens at 575 ms and Ctrl at 600 ms. USB releases the unaffected key after 4 ms and the affected key at 665 to 669 ms. Delaying the version reply by 4 ms moves the affected release to 669 to 673 ms. In both cases the battery levels and next Ctrl+P sequence match without an injected restart. With a short queue error, a full queue containing an old status or ten bytes left for an error behind queued reads, USB releases at 689 to 692 ms. All 30 cases recovered both battery readings and delivered the next shortcut once without restarting or reopening either radio. These times assume the release reaches the Neuron.

The stock handler at `22d9e` reads the six bytes from `100000a4` and `100000a8`. The replay supplies synthetic values. With the radio state byte at `20003880` set to 1, 2 or 3, repeated role selection (`0013`) returned `0104` and repeated enable (`0011`) returned `0101`. All three startup queries succeeded. Use the [existing radio session](#returning-to-an-enabled-radio) when possible. Interrupt timing and on air delivery remain unmeasured.

### Scanner restart with the radio still running

After a scanner restart the radio may already have a role. The [startup sequence](../firmware/dygma/defy/rp2040/src/coprocessor.rs) checks application status, radio identity and version before selecting the role. A busy reply (`0104`) to that first role selection now requests one disable. If accepted, the existing pairing procedure retries role selection with increasing delays within one timeout. It keeps the selected address. Other commands cannot trigger this recovery. A refusal to stop leaves the mixed build available for cable service. It does not retry disable.

In the paired simulation the previous image stalled 9,220 µs into a restart. With both radios initially active and each still busy for two role requests after stopping, the revised scanners each issued one disable at all three simulated reply speeds. Each completed the same typing, lighting, battery and shutdown checks as a cold start. The [rejection test](../firmware/dygma/defy/rp2040/src/board/tests/usb/restart.rs) covers a refused disable, a busy status at the power step and an unrelated role failure on each side. Physical stop timing remains unknown.

In six timed runs the cabled radio returned `0x0102` to the only disable request and never opened a pipe. The other hand recovered over simulated RF. The cabled scanner held left Ctrl or right P from 5 to 140 ms. USB reported one press at 15 or 19 ms and one release at 145 ms, giving 16 transitions in each run. The cable was present at startup in these six cases.

Six more runs attach the cable at 80 ms while the same switch is held. The test allows 40 ms for the Neuron to recognise the scanner and then applies the normal 20 ms USB report limit. The Neuron recognised either hand at 108 or 112 ms. USB delivered the key two milliseconds later and the release at 145 ms in all six cases. This tests a key held through reconnection.

Twelve runs release the switch at 90 ms, after the cable arrives but before the Neuron recognises the scanner. USB must never report that earlier press. Six runs wait for an idle connection. The [cable detector](../firmware/dygma/defy/rp2040/src/board/idle.rs) spaces probes by at least 95 ms to use the 100 ms watchdog wake. The test allows 120 ms from release for the idle connection. The other six runs press the same switch again at 165 ms and release it at 205 ms. Only that fresh tap may reach USB. Both transitions must arrive within 20 ms of the physical event. All runs check the subsequent shortcuts for extra or missing reports.

With scanner `28daea92` the idle connection completed at 204 ms, 124 ms after attachment. A fresh tap brought the connection up at 168 ms and USB reported the press at 170 ms and release at 210 ms. Neither hand replayed the earlier press.

### Releases during cable recognition

The [boundary replay](../firmware/dygma/defy/rp2040/src/board/tests/usb/timed.rs) holds left Ctrl or right P from 5 ms, attaches the cable at 80 ms and releases the switch at each millisecond from six milliseconds before recognition to six after. The same switch closes again at 165 ms and opens at 205 ms. Each of the 13 release times runs on both hands at three reply speeds. The replay tests the first key alone, both keys released together and a second key held until 140 ms. That gives 234 short runs.

When the radio refused to stop, scanner `28daea92` sometimes sent the old switch state in its first cable report. For example, releasing Ctrl at 106 ms and recognising the half at 108 ms produced an extra press at 110 ms and a release at 111 ms. The debouncer still considered Ctrl held when the first report was prepared.

The [scanner](../firmware/dygma/defy/rp2040/src/lib.rs) waits for pending releases before the first report when the radio needs startup. It retains a held key if the contact closes again. Applying the wait to a working RF handover also removed a valid six millisecond tap in the host replay, so the [handover](../firmware/dygma/defy/rp2040/src/radio.rs) records the radio state when the cable takes over. Established links keep their original timing.

With `a9739ab4` all 78 single key runs passed. Releases up to one millisecond after recognition produced no old press. A key still down at the first USB report appeared once and released five milliseconds after the switch opened. The next tap appeared at 169 ms and cleared at 210 ms in every case. These are simulated timings with clean contacts. A separate host test checks contact bounce with another key held.

The [two key tests](../firmware/dygma/defy/rp2040/layout/rf_peer.py) assign Ctrl and P to separate rows of the same half. The left releases Ctrl first and the right releases P first in the staggered cases. Both switches close at 5 ms. When both keys are still down at the first report, USB must send Ctrl before P. When both open together, USB must release P before Ctrl. If only one key remains held, the first report may wait for the other switch to settle. The replay checks every report, including the next tap, so a stale modifier or an extra press fails the test.

All 156 paired cases passed on the same scanner. In 48 runs both keys opened before the first report and USB stayed quiet until the next tap. In another 48 only one remained held. Half of those reported it at the usual time, and half waited one to four additional milliseconds. In the remaining 60 runs USB sent Ctrl before P and preserved the release order. Every fresh tap produced one press and one release.

### Contact bounce during cable recognition

The [ARM replay](../firmware/dygma/defy/rp2040/layout/rf_peer.py) starts with both keys down. At each of the same 13 offsets it either opens one switch for 3 ms during a hold or briefly closes it for 1 ms a millisecond after release. The second switch stays held until 150 ms. The first key is tapped again at 165 ms.

Scanner `a9739ab4` sent 12 unintended presses during the brief closures. For example, when Ctrl opened at 108 ms and closed again from 109 to 110 ms, USB received Ctrl and P at 110 ms instead of P alone. The raw and stable samples agreed temporarily.

The [debouncer](../crates/split-matrix/src/debounce.rs) now checks the remaining settling time of each held switch as well as the latest sample. The scanner uses this check only for the first cable report after the radio becomes unavailable. In 156 simulations with `77c8cb30` it omitted all 12 unintended presses and preserved every hold and subsequent tap. The first report could wait up to 8 ms longer for a bouncing hold. This measures simulated contact patterns, not the switch characteristics of a physical Defy.

### RF transmit acknowledgements

The coprocessor builds command `8002` with a two byte status at `25056` and `2645e`. The stock scanner records the number of bytes submitted at `13fb6`. The ARM replay seeds an outstanding write of 11 bytes on each pipe. Status 2 left all 11 bytes queued at `136e6`. Status 0 took the path through `13484` and `1844`, advanced the buffer and cleared the pending count. This confirms local acceptance by the coprocessor. Delivery to the Neuron still depends on the radio link.

The Rust adapter normally waits for one outstanding RF request at a time. It holds queued keys until a successful acknowledgement, with exceptions for a [final release](#wake-with-a-missing-key-reply) and a [missing release reply](#loss-after-local-acceptance). Status 2 leaves the original deadline in place. Other nonzero responses stop the session and report the code. This conservative error policy differs from stock, which has additional retry paths. A blocked send leaves the command queued without starting a timer.

Closing the pipe clears fragments and queued taps. The next Neuron handshake sends the current debounced keys. A timeout or rejection can occur while the gateway still reports a connection. If the confirmed or outstanding snapshot contained held keys, the adapter queues one release and retains it while transmission is blocked. It never resends an uncertain press. Once the transport accepts the release, the adapter ignores ambiguous acknowledgements until the [status reply](#delayed-radio-replies). Delivery still requires a working upstream link.

The [Neuron USB tests](../firmware/dygma/defy/neuron-wireless/tests/usb/rf/scanners.rs) connect both Rust scanners to the Neuron RF model with `Release::LatchedLoss` and a simulated USB host. The 32 Ctrl+P cases cover either hand, a key held or released during the outage, a gap of zero or 8 ms and four starting conditions. The scanner is idle, owes a read, has a probe in flight or loses the status reply after that probe. Only the disconnected hand releases its keys. Reconnecting restores held keys and lighting without repeating released keys. A separate test withholds the read reply while keeping the gateway online and blocks the first release attempt. The 200 ms timeout is a test input.

The adapter shares debounce, commands, lights, key reports and battery feedback with the cable path. The [tests](../firmware/dygma/defy/rp2040/tests/radio.rs) drive the Neuron connection state machine and matrix callbacks on both pipes, including a repeated probe, fragments, consecutive commands, rejected sends and a complete tap under backpressure. The queue holds eight changed snapshots. Further changes replace the newest snapshot so the final release is preserved, but intermediate taps may be lost under sustained blockage. The [wired test](../firmware/dygma/defy/rp2040/tests/wired.rs) delivers both battery percentages and repeated status readings through the Neuron filter while a layer key changes.

### Interrupts during pairing

The [sleep loop](../firmware/dygma/defy/rp2040/src/board/idle.rs) services a selected SPI transfer until the FIFO drains. Sleeping between the coprocessor header and body could otherwise exceed the transfer timeout. An LED transfer can still run during sleep. A queued radio event waits for DMA completion or a key report that has priority. Setup can shorten an 8 ms cable sleep for a retry or timeout even when SPI is blocked.

In the register model, the [shared bus](../firmware/dygma/defy/rp2040/src/board/shared.rs) enables GPIO 24 rising edges for a radio adapter. It reads the level and latched edge together in `INTR3` and clears only the rising edge, using the [RP2040 register definitions](https://github.com/raspberrypi/pico-sdk/blob/master/src/rp2040/hardware_regs/include/hardware/regs/io_bank0.h#L5902-L5927). The column inputs use a different register. A high level wakes the link once. Another pulse can wake it again even if the low interval was missed. The wired lab leaves GPIO 24 alone.

The [scheduler tests](../firmware/dygma/defy/rp2040/src/board/tests/shared/pairing/sleep.rs) inject a simultaneous key press and ready pulse at every microsecond from 0 to 801 after starting LED DMA, across timer wrap. All 1,604 cases delivered one layer press and release and opened the correct pipe. A missing disable status triggered the identity check at 214 ms and a busy role retried at 215 ms. A blocked link woke at 214 and 414 ms. For an outstanding role request expiring at 214 ms, a pulse 500 µs early allowed completion. A pulse 1 µs early, exactly on time or 1 µs late delivered battery data without issuing the expired write. These are simulated timings.

### Untethered scheduler

The [board scheduler](../firmware/dygma/defy/rp2040/src/board/idle.rs) uses the radio adapter's current mode. During startup, `RadioStartup::cable` gives the cable ownership and `resume` returns to RF after detachment. The scheduler keeps the SPI decoder and finishes any LED DMA. During the initial quiet interval it leaves the ready interrupt off and sends no radio commands. Check `RadioStartup::outcome` between cycles. On `Ready`, use `finish` and retain the bus and scheduler. An error or timeout still needs handling by the caller.

Once untethered, the half makes no wired Neuron requests. Key and data traffic goes ahead of battery queries. Before a transaction starts, the link can withdraw a queued report when the cable returns or its deadline expires. A write already requested finishes its grant sequence. The matrix, lighting, battery monitor, pending radio operations and watchdog supply separate deadlines. Idle columns and the coprocessor can wake the core before its alarm.

The [register tests](../firmware/dygma/defy/rp2040/src/board/tests/shared/pairing/sleep/wireless.rs) drive both hands from an initial quiet interval through all eight startup commands, a pipe notification, the Neuron handshake, lighting, three battery queries and a key press and release. With steady lighting and no pending work each hand woke eight times in 800 ms to service the watchdog. Neither hand selected the wired Neuron. A blocked press could not escape after a timeout or a cable change. Both sides also resumed setup with half a disable reply already buffered.

The model supplies cable transitions, the stored address, the quiet interval and coprocessor responses. The hardware entry still runs only the wired driver. The tests do not establish the installed loader timing or prove physical RF, cable detection or power consumption.

The optional `shared-spi` [bench entry](../firmware/dygma/defy/rp2040/src/board.rs) takes the stored RF address and measured startup delays from its caller. It keeps one scheduler and SPI decoder through startup and scanning. The driver refuses to transfer matrix ownership while the cable owns it. The [register tests](../firmware/dygma/defy/rp2040/src/board/tests/shared/pairing/sleep/wireless.rs) exercise that transition on both hands. The installed image still calls `run_wired`. No production cable detector, radio power sequence or automatic selection is enabled.

### Scheduled halves on USB

In 18 [sleep and cable cases](../firmware/dygma/defy/rp2040/src/board/tests/usb/sleep.rs), both hands start on RF and enter sleep. At 2,200 ms the model connects the left cable, right cable or both. At 2,600 ms it removes them. Three radio timings cover shortcuts after each transition and shortcuts starting exactly at each transition. All 54 Ctrl+P sequences produced four ordered USB reports each, with every edge arriving in under 20 simulated milliseconds. The runs with no input during the transition verify that inserting a cable alone wakes both hands. The test supplies the connector state directly. It does not measure detection delay.

The session selects an entry by half, operation and scanner package SHA256. The host cannot supply page hashes or an erase length. Unknown or duplicate requests stop before reset. During stock recovery the scanner read checks the suffix and compares each page in the requested region against stock. The Neuron offers the smallest approved prefix containing every changed page, never a larger one. The host must confirm that exact selection before the simulated bus permits writes. Already matching stock stops without erasing. The normal installer has no access to this protocol.

The [USB tests](../firmware/dygma/defy/rp2040/src/board/tests/usb.rs) connect both RP2040 register models to the Neuron bridge, RF selector and USB keyboard. The [coprocessor model](../firmware/dygma/defy/rp2040/src/board/tests/usb/bus.rs) answers the SPI commands, queues replies and signals ready. It uses delays of 0, 100 and 350 µs with at most 72, 11 and 5 bytes per read respectively. The gateway runs once per simulated millisecond. Within each interval a sleeping half waits for a deadline, DMA, ready or column event. The model supplies cable presence, a failed transfer on unplug and matching addresses. It does not measure airtime or model a physical connector.

An earlier trial with a fixed 5 ms debounce lost a 6 ms P tap with Ctrl held. P closed at 275 ms, settled at unplug at 280 ms and debounced open at 286 ms. The RF handshake finished at 288 ms. The half had been sending only the final matrix. On return to an already open RF pipe, [Radio](../firmware/dygma/defy/rp2040/src/radio.rs) now queues fresh debounced changes in its existing eight entry queue. Handshake reads take priority until the acknowledgement. Unconfirmed changes expire at the 50 ms cable timeout or on link loss, disconnection or cable return. A later connection gets the current matrix. The [radio tests](../firmware/dygma/defy/rp2040/tests/radio.rs) cover acknowledgement at 49 and 50 ms across timer wrap and loss of the pipe.

All 360 typing trials delivered exactly four expected keyboard reports. Twelve held Ctrl+P through repeated cable changes. Another 340 varied the edge from 8 ms before to 8 ms after a cable change, with either key held and either one or both cables moving. Eight stalled the USB endpoint until after both keys were released. The tests check the full reports, including the final release.

The [loss tests](../firmware/dygma/defy/rp2040/src/board/tests/usb/loss.rs) disconnect one pipe for 60 ms. In 26 shortcut trials the second press would reach USB at 224 ms. Dropping the pipe at or before that tick suppressed the second press. Later drops released just that hand on the following tick. No old press returned on reconnect. Eight more trials checked the layer on the remaining hand during loss and on both hands after a held or released layer key rejoined.

### Wake with a missing key reply

The [sleep tests](../firmware/dygma/defy/rp2040/src/board/tests/usb/sleep.rs) let both hands go dark and enter sleep before pressing Ctrl or P at 2,300 ms. With a missing acknowledgement and no disconnect signal, USB saw the press at 2,304 ms. Originally, with a 5 ms debounce, a switch released at 2,325 ms could remain down on USB until 2,506 ms. The next tap was lost because the scanner waited for a reconnect that never happened.

Once SPI finishes the press write, the scanner can send a final release if the raw and debounced matrices are clear and there are no other queued presses. It discards ambiguous write acknowledgements until a [status reply](#delayed-radio-replies) and then reports the current matrix. A pipe change or cable takeover cancels the pending release. If a key write expires with keys still down, the scanner sends a neutral report and waits for all keys on that hand to come up before requesting status. This can cut a hold short and suppress further input on that hand during recovery. It avoids replaying the uncertain press. A second timeout on the empty baseline stops the session.

All 24 simulated trials passed. Eight used a 60 ms disconnect and eight used a 5 ms gateway pause with no disconnect signal. On the latter path the first release reached USB 4 to 6 ms after the switch opened. Six holds ended around or beyond the 200 ms request deadline. Both hands restored key and strip lighting and the next tap reached USB exactly once. Two more trials kept overlapping Shift changes in order. These timings use the simulated scheduler and gateway. They do not measure physical RF latency or prove delivery when the upstream link is unavailable.

### Loss after local acceptance

The [gateway model](../firmware/dygma/defy/rp2040/src/board/tests/usb/bus.rs) can discard one matching matrix packet on the way to the Neuron while the coprocessor acknowledges the write normally. Neither end sees a disconnect. In the original failure, Ctrl went down at 226 ms while P was held. Losing the release at 266 ms hid the next Ctrl press at 272 ms. USB saw a single hold until 302 ms.

After a write that clears a held bit, the [scanner](../firmware/dygma/defy/rp2040/src/radio.rs) schedules a fresh report after 3 ms. On the negotiated Rust link it schedules one [final copy](#losing-the-final-release) 6 ms after the first refresh. A new debounced change, cable takeover, disconnect or new handshake cancels an unsent refresh. Neither timer needs a matrix scan. A due refresh takes precedence over an ordinary lighting read. The Neuron ignores identical key states.

If a write adds no new presses and its local reply is missing after 3 ms, the half requests [status](#delayed-radio-replies) once the transport has capacity. On the negotiated link, if the release is still current and no later change is queued, that attempt counts towards the same three reports. The next deadline uses the original send time. Otherwise the half preserves the pending change through synchronisation. This short deadline never retries a write that adds a press.

The [delivery tests](../firmware/dygma/defy/rp2040/src/board/tests/usb/delivery.rs) ran 90 shortcut cases across both hands, three reply timings and tap gaps of 4, 5, 6, 20 and 200 ms. Each lost the release packet, its local reply or the first refresh's local reply. All six USB transitions arrived in order. In 12 partial releases Shift cleared after 7 or 13 ms with one or two packets lost. The other key stayed down. In 24 [lighting trials](../firmware/dygma/defy/rp2040/src/board/tests/usb/lighting.rs), both halves left the momentary layer within 11 simulated ms after one loss and 17 ms after two. The key LED updates were simultaneous with both halves on RF and at most 3 ms apart with one cable.

Four simulated typing runs each sent 20 taps. With a 1 ms gap within each pair, the active hand sent 60 key packets for 40 changes. With a 20 ms gap it sent 80. These counts exclude the connection snapshot. The idle hand sent no further keys. USB saw exactly 40 changes per run, each 4 ms after the simulated switch changed. The wired lab image still omits RF.

### Restarting the radio during use

The [scheduled driver](../firmware/dygma/defy/rp2040/src/board/shared.rs) now handles an empty `4001` on a running adapter. It clears outstanding radio operations and battery readings, keeps the matrix and cable running and repeats application startup after the configured quiet interval. The device address must match the six bytes from the original startup. An identity mismatch or expired request stops recovery before the pipe can open. The test interval of 2 ms and timeout of 200 ms are synthetic.

The [half](../firmware/dygma/defy/rp2040/src/radio.rs) asks for a fresh handshake if the Neuron misses the disconnect. After local acceptance, one retry is due in 50 ms if no probe comes back. After a second accepted attempt the next debounced input can start another exchange. A Neuron probe cancels a pending retry. Two probes can cross on the link, so a second probe while waiting for `CONNECTED` must leave the first acknowledgement valid.

The half reports positions that might already have reached the Neuron in the [handover](#short-taps-during-radio-restart). If the Neuron already released a key, it suppresses that key until the switch opens. A key still held on the Neuron stays down until release. A sustained outage can still lose input.

The [restart tests](../firmware/dygma/defy/rp2040/src/board/tests/usb/restart.rs) use a single simulated Neuron session throughout each trial.

* In 48 trials one hand restarted at 240 ms with Ctrl or P held, with or without the original write acknowledgement. A visible disconnect released the key at 241 ms without a second press. When the Neuron missed the outage, a release at 242 ms arrived at USB at 249 to 261 ms. A release at 340 ms arrived at 344 ms. The other hand kept its original USB timings. The next tap and both layer displays recovered.
* Twelve cable trials unplugged during or after recovery. Four trials kept a 6 ms tap through an idle restart. Four more lost one or both initial probes and delivered the next 6 ms tap. Neither hand kept probing while idle.
* Four checks across timer wrap stopped on a missing identity reply or a different address.

### Interrupted lighting packets

When the Neuron missed a restart at 240 ms, a layer key on the other half closed at 244 ms. The old session sent a lighting mode update before the new handshake. The half rejected command 21 at 255 ms and the scheduled driver returned an error. While waiting for the Neuron's probe after a restart, the [radio adapter](../firmware/dygma/defy/rp2040/src/radio.rs) now discards stale display, sleep and battery updates. It still checks the sender and frame integrity. The handshake restores the current lighting.

Once connected, the half can defer a new read for up to 3 ms while a switch settles. An existing read finishes normally. Repeated data notifications keep the original deadline, including across timer wrap. Settling already requires a matrix scan every millisecond, so this adds no periodic wake. The [USB gateway fixture](../firmware/dygma/defy/neuron-wireless/tests/usb/rf/scanners.rs) holds a deferred packet and reports no free space until the half reads it.

The [restart trials](../firmware/dygma/defy/rp2040/src/board/tests/usb/restart.rs) deliver an incomplete 34 byte underglow packet in complete coprocessor frames. They model 350 µs reply delays with at most five bytes per SPI read. They check the old and new strip colors on both halves, one release of the held key and one further tap.

* All 132 cases covered the 33 possible cuts on either hand with the outage visible or hidden from the Neuron.
* Another 82 trials moved the layer press from 234 to 274 ms. The two halves recovered the selected layer and returned to the base layer.
* Across 182 trials the switch opened from 280 to 370 ms. USB received the release in 4 to 7 simulated milliseconds. Before deferral the left hand took up to 10 ms in the same sweep.

### Interrupted coprocessor frames

The outer `DS` reply can span several SPI reads. After a reset, even one byte left in the decoder could prevent the next `4001` from reaching the half. The [SPI decoder](../firmware/dygma/defy/rp2040/src/coprocessor/spi/burst.rs) checks for an empty restart notification with its exact checksum at the start of a new read. If those bytes finish a valid enclosing frame, that frame wins. With no unfinished frame the normal decoder delivers a restart immediately.

Only a complete, isolated notification following an unfinished frame schedules a 4 ms deadline. The scheduler defers new writes and services ready reads first. With no continuation it discards the partial frame and delivers one restart. There is no periodic check. A fresh key can settle during this wait. If the last confirmed matrix was empty and no key write might have reached the radio, the half keeps the fresh press through the handshake.

* Across 10,240 decoder tests the notification followed every cut in a 10 byte acknowledgement and a 72 byte read reply, with all 128 ways to split the eight notification bytes across reads. Each case recovered once across timer wrap.
* In 7,296 trials the same bytes appeared in every possible position in a 64 byte payload. A continuation ready at the deadline preserved the original frame. A checksum ending in `44` completed immediately. Corrupt notifications and a damaged enclosing frame did not restart the radio.
* In 852 [USB trials](../firmware/dygma/defy/rp2040/src/board/tests/usb/restart.rs), both hands recovered from all 71 cuts with three reply timings, whether or not the Neuron observed the disconnect. Another 28 tests covered a 6 ms tap during recovery or after an idle interval. The previous code lost a tap starting 1 ms after the restart.

The 4 ms window is a model assumption. An embedded notification isolated across reads for longer can still look like a restart. This path does not recover a restart bundled with other bytes in the same read after a truncated frame, or a reset while chip select remains asserted.

### Lost SPI grants and confirmations

A simulated reset while waiting for permission to send a key previously stopped the [link](../firmware/dygma/defy/rp2040/src/coprocessor/spi.rs) with `UnexpectedCommand` at 203 ms. If the coprocessor returns READY or DATA_READY instead of a grant, the half knows it has not sent the key. It accepts a restart or, after 3 ms from submission, asks for application status before trying the queued keys again. A read interrupted by DATA_READY gets one further request. Repeated DATA_READY without a body returns an error and leaves the link idle.

After sending a key, a half that loses the confirmation cannot tell whether the Neuron received it. The [Neuron model](../crates/usb-composite/src/rf.rs) now remembers the last RF matrix it accepted from each hand across an RF disconnect. When a hand rejoins, the Neuron suppresses a held key only if it already saw that key and has since released it. With no RF history it still suppresses a possible duplicate. Cable registration clears the history. This adds no traffic.

The [restart tests](../firmware/dygma/defy/rp2040/src/board/tests/usb/restart.rs) injected 132 faults during a press or release across both hands and three reply speeds. Twelve lost grants recovered within 8 simulated milliseconds. The other 120 cases restarted before the grant, confirmation or acknowledgement read, with the disconnect visible to the Neuron in 60 cases. All 12 previously missed presses were recovered. Each of the two taps per case produced one press and one release. The first press arrived within 25 simulated milliseconds.

A visible disconnect at 205 ms released an already delivered press at 206 ms even though the switch stayed down until 280 ms. The timings exclude physical radio latency. The wired lab image still omits RF.

### Short taps during radio restart

Before this change, 140 of 300 simulated pairs of 6 ms taps lost a press. In 120 cases the first press never reached the Neuron. In 20 it arrived but the next tap disappeared. The [scanner](../firmware/dygma/defy/rp2040/src/radio.rs) now retains its queue of eight matrix reports during the existing 50 ms handover window. If the queue is empty it keeps the debounced held state, since the coprocessor can acknowledge a write locally and still lose it. Later releases stay behind the press. A further restart within the window does not extend it. Cable takeover and expiry discard the queue.

The [Neuron](../crates/usb-composite/src/rf.rs) acknowledges a queued report in its existing connection reply only when it has already received that report from the same hand. Skipping the duplicate saved 1 ms in six delayed release tests. The [current handshake](#repeated-presses-after-lost-releases) also checks the identity of each held press.

The session selects an entry by half, operation and scanner package SHA256. The host cannot supply page hashes or an erase length. Unknown or duplicate requests stop before reset. During stock recovery the scanner read checks the suffix and compares each page in the requested region against stock. The Neuron offers the smallest approved prefix containing every changed page, never a larger one. The host must confirm that exact selection before the simulated bus permits writes. Already matching stock stops without erasing. The normal installer has no access to this protocol.

The [USB tests](../firmware/dygma/defy/rp2040/src/board/tests/usb/restart/taps.rs) ran 652 scenarios with a simulated Neuron and both halves.

* All 600 interruptions of a press or release delivered both taps once in order. The gap between taps varied from 5 to 80 ms. Across 120 deliberately dropped first presses, USB saw the press 12 to 25 ms after switch closure. The 120 forwarded first presses arrived in 4 ms without retransmission. The second press arrived within 21 ms in all 600 cases.
* All 24 trials with a successful local acknowledgement kept both taps, including 12 where the radio dropped the first press.
* In 24 trials with Shift held, a hidden restart preserved the modifier. A visible disconnect released it. Subsequent taps then arrived without Shift until the user released and pressed it again.
* In four longer outages, losing one or both probes discarded the expired tap and delivered a fresh tap once.

These timings reflect the model and exclude physical radio latency.

### Repeated presses after lost releases

The Neuron missed a second press in 84 of 288 restart trials. Every failure followed the loss of both the release and its 3 ms refresh. The two presses looked like one continuous hold.

The [scanner](../firmware/dygma/defy/rp2040/src/radio.rs) now flips one bit per switch on each debounced press. It stores those bits with each queued report so a retry preserves the original press. If a key is still down but its bit has changed, the Neuron emits a release for that key before processing the new press. Other held keys stay down. There is no extra poll, timer or radio packet.

The Rust endpoints negotiate the [private format](../crates/dygma-protocol/src/rf.rs) in the existing RF `CONNECTED` exchange.

* The half offers `DFK4` with no held keys. `DFK5` includes five held rows and five rows of press bits. `DFK6` means those ten bytes describe the first queued report.
* The Neuron replies with `0x40 | (session << 1) | seen`. The low bit requests that the half skip an exact queued match. The five session bits identify the current agreement on that hand. Older offers and replies do not enable the extension. An empty reply keeps five byte key reports for that connection. A second confirmation after connection no longer resets the agreement or repeats the lighting and settings setup. Stock handshakes with an empty request still receive an empty reply.
* On the negotiated link, a valid `HAS_KEYS` frame with an empty payload means all keys are up. The six bytes of framing include the CRC. Five zero rows also decode as all up. A nonempty report starts with five matrix rows. When any held switch has its alternate bit set, one byte follows for each occupied row, in row order. A single key takes five or six payload bytes. The [protocol tests](../crates/dygma-protocol/tests/rf.rs) cover 1,024 row and bit combinations, malformed data and strict five byte decoding outside the negotiated link. A compact report already in flight can finish during cable takeover without carrying the press history into the next session.

The session selects an entry by half, operation and scanner package SHA256. The host cannot supply page hashes or an erase length. Unknown or duplicate requests stop before reset. During stock recovery the scanner read checks the suffix and compares each page in the requested region against stock. The Neuron offers the smallest approved prefix containing every changed page, never a larger one. The host must confirm that exact selection before the simulated bus permits writes. Already matching stock stops without erasing. The normal installer has no access to this protocol.

The [USB tests](../firmware/dygma/defy/rp2040/src/board/tests/usb/restart/taps.rs) cover 432 sequences of three taps with up to three lost copies of each intervening release. They exercise both hands, three reply speeds, optional Shift on the other hand, four restart times with visible or hidden disconnects, and runs without a restart. All three presses arrived once in order. Without a restart each press took 4 simulated ms, with 13 key packets including connection and refreshes. Across the restart cases the second press took 4 to 25 ms. The third still took 4 ms. At the slowest speed a visible restart at 252 ms left the last refresh pending until the next press replaced it. Twelve further trials held the second press through restart without duplicating it. Six recovered a partial release with Shift held on the same hand.

The bit distinguishes one missed release between observed presses. Two missed press cycles on the same switch can return the bit to its previous value.

### Losing the final release

In the [paired USB simulation](../firmware/dygma/defy/rp2040/src/board/tests/usb/final_release.rs), dropping both previous reports left Ctrl or P down for over a second if typing stopped. A genuine hold produced the same USB state. The half now sends a third report on a negotiated link. If it is assembling a partial incoming frame, the final timer can extend from 6 to 18 ms. Completing the frame restores the earlier deadline. This kept a fragmented lighting update during radio restart from delaying the next press by 1 ms.

With normal local replies, USB released the key in 4, 7 or 13 simulated ms for zero, one or two dropped packets. A genuine hold sent no extra key packets. If all three reports disappear and the link stays up, the next [idle report](#idle-matrix-in-the-status-report) can release a stuck hand. There is no periodic key poll or hold timeout.

| Isolated release | Previous two reports | Three compact reports |
| --- | ---: | ---: |
| Gateway bytes from half | 22 | 18 |
| SPI transfers | 18 / 18 / 24 | 27 / 27 / 36 |
| Half wakes over 110 ms | 6 / 8 / 10 | 7 / 10 / 13 |
| Wakes over the next measured idle second | 11 / 15 / 19 | 11 / 15 / 19 |

Columns use the same three coprocessor reply profiles, in order, with immediate replies, 100 µs delay and 11 byte fragments, or 350 µs delay and five byte fragments. The idle sample starts 210 ms after the switch opens. Partial releases still carry the occupied rows. A trial with explicit Neuron acknowledgements used 16 gateway bytes on a healthy link and 32 with two losses. It also put the two RF lighting updates 1 ms apart and added a status request during a wake trial, so it was discarded. None of these counts establishes physical airtime or battery use.

When both radio reports disappeared, losing a local reply also cancelled the final retry in 72 of 96 initial trials. The next tap missed its deadline in 24. With the retry budget preserved across status requests, all 324 combinations passed. The simulation dropped the first two radio reports and independently delivered, withheld or delayed each of three local replies, on both hands at three speeds with and without Shift. USB received the release in 13 to 14 ms and the next press in 4 ms. There were exactly three attempts and one status request per missing or delayed reply. The [QEMU backlog tests](connection.md#paired-rf-backlogs) check the variable frame sizes separately.

### Idle matrix in the status report

On a negotiated RF link an idle half substitutes command `0xa9` for the existing once per second charge status message. The top five payload bits carry the session. The low three encode status 0 to 3 directly and 255 as 4. Any held switch or unsupported status keeps the ordinary command 41. Both frames use seven bytes. There is no extra timer. The Neuron applies the battery reading and, if needed, releases only the reporting hand. The [queue rules](connection.md#key-reports-behind-battery-readings) preserve the order of this report and later presses.

The [paired tests](../firmware/dygma/defy/rp2040/src/board/tests/usb/final_release.rs) dropped all three copies of a release at 240 ms. The next status cleared the hand at 1,041 to 1,045 simulated ms. Losing that status as well delayed recovery to 2,041 to 2,050 ms. A real hold survived. A stale status after a visible or hidden reconnection could not release the new hold. The measured idle wake counts stayed at 11, 15 and 19. This does not establish battery life.

Recovery still needs an ordered link and a delivered report. A missing status cannot distinguish a hold from a lost release. The session repeats after 32 negotiated connections and can repeat after a controller restart. This behaviour is only in the model. Neither wired lab image contains the radio service.

### Layer timing with the RF selector

The stock selector checks USB every 250 ms. In the model the first RF layer was still unset at 179 ms even with USB ready. For a wireless board using `Release::LatchedLoss`, [Pair::step](../crates/usb-composite/src/rf.rs) now lets a ready USB host trigger the first check at the next `CheckUsb` step. The [selector](../crates/dygma-connection/src/lib.rs) keeps the ordinary deadline with Bluetooth active or forced, during pairing, and once the host is present. Stock replay still uses `Selector::step`.

The [lighting trials](../firmware/dygma/defy/rp2040/src/board/tests/usb/lighting.rs) press a momentary layer key at 180 or 420 ms and release it 100 ms later. Across 48 trials the key LED transfers on both hands finished within 9 simulated milliseconds of each edge, including debounce. Both RF hands finished in the same millisecond. The largest gap was 1 ms with two cables and 3 ms with one. Both key frames and both underglow frames had the expected colours on each hand. This measures the model at 1 ms resolution. The hardware entry is still wired only.

### Comparing the scanners

Run [the lab checks](../firmware/dygma/defy/rp2040/layout/test.sh) to repeat the [matrix comparison](../firmware/dygma/defy/rp2040/layout/replay.py). The ARM replay calls the 2.6.0 scanner at file offset `fdb4` every millisecond with modelled GPIO and timer inputs. Setup at `fd56` sets 20,000 ticks. The check at `10290` accepts an edge when more than that interval has elapsed since the previous accepted edge for that switch. The stock column records submission to `10814`. The Rust column records the wired SPI report in the lab model. Neither measures physical USB latency.

| Switch input in ms | Stock submission in ms | Rust wired report in ms |
| --- | --- | --- |
| Down 30, up 70 | 30, 70 | 33.383, 74.383 |
| Down 30, up 45 | 30, 51 | 33.383, 49.383 |
| Down 30, up 31, down 33, up 70 | 30, 70 | 37.383, 74.383 |
| Single pulse from 30 to 31 | 30, 51 | None |
| Two taps from 30 to 40 and 50 to 60 | 30, 60 | 33.383, 44.383, 53.383, 64.383 |

Stock accepted a clean press earlier. Rust rejected a one millisecond pulse and separated two fast taps. Both kept the bounce trace to one tap. Each stock scan read 40 individual column levels. Rust reads five groups of eight and scanned just once during the 100 ms idle trial. The harness sets the stock scan rate, so the idle trial cannot establish stock wake frequency or energy use.

For 20 alternating 40 ms taps, the stock scanner submitted 40 changes with either a 1 ms or 20 ms gap within each pair. The [Rust RF model](#loss-after-local-acceptance) sent 60 or 80 key reports respectively, excluding the connection snapshot. This compares matrix messages at two stages. Stock packet buffering, retries and actual radio airtime remain unmeasured. Battery service, LED updates and the watchdog can wake the Rust processor independently of scanning. Compare current draw at the same brightness, connection, idle settings and input pattern before drawing a battery life conclusion.

### Switch timing across both halves

The [debouncer](../crates/split-matrix/src/debounce.rs) gives a clean switch 4 ms on cable and 3 ms on RF, for both press and release. The gateway adds one tick to RF in the [paired model](#loss-after-local-acceptance). A switch changing again within 5 ms gets the full 5 ms from its last change. Each switch keeps its own deadline through a cable change. These intervals count millisecond ticks. A transition just before a tick can settle almost a millisecond earlier in elapsed time.

A trial with a 2 ms press and a 5 ms release turned Ctrl followed by P into Ctrl+P. The old fixed 5 ms interval also produced a shortcut with Ctrl on RF and P on cable. The [timing tests](../firmware/dygma/defy/rp2040/src/board/tests/usb/timing.rs) now distinguish a 1 ms gap from a 1 ms overlap in all 24 combinations of key positions, connections and gateway delays. Twelve more trials rejected a short glitch and reported one bouncing tap followed by two clean taps. Physical RF delay can vary.

Shorter filtering can admit longer glitches. With one sample per millisecond, the shortest isolated pulse accepted by the tests is 4 ms on RF and 5 ms on cable, previously 6 ms on both. A change after a press has already reached USB cannot retract it. Verify switch chatter and mixed connection timing on recoverable hardware before deployment.

### Matrix and lighting wakes

The first call to `Radio::advance` samples the matrix. Once the raw and debounced keys are clear, only a column interrupt requests another sample. Held and settling keys use a 1 ms timer. After handling frames and draining reports, `Radio::wake` tells the board whether to watch the columns and when it next needs a timer. Static lights have no frame deadline. A blocked transport waits for capacity, while the matrix and animations keep their own deadlines. Battery requests use the monitor's separate deadline when the transport is ready.

In simulation, a 15 ms press across clock wrap took 19 samples from the first column event through the debounced release on each hand. Battery replies, rainbow frames and a layer change took no extra matrix samples. This measures the radio adapter. The [wired lab](defy-halves.md#idle-and-wake) also services the Neuron over SPI.

These are offline protocol tests. Board code still needs verified startup, interrupt routing, physical discovery, pairing storage, loss detection and transport selection. The radio adapter is separate from Bluetooth host support. No physical RF path is enabled in the lab image.

## Coprocessor startup

**Stock can reuse an installed coprocessor application.** It checks a separate loader first. The [historical RF loader](#historical-rf-loader-replay) can leave its command window without a request from the scanner. Neither SPI presence nor the loader's version reply proves that the application runs. Keep coprocessor traffic disabled on the physical board pending verification.

The stock scanner includes a second image in file range `21a60..31924` (end excluded). This region has 65,220 bytes and SHA256 `7f9088d62875e59c8fafad2a72513c37e2e49cbe2b8e2cf819a04bd28eb65187`. Its first words are `20008000` and `00027405`. For static inspection use the same ELF as in [the trace](stock-half.md#reproduce-the-trace) with `llvm-objdump --triple=thumbv7em-none-eabi -d --no-show-raw-insn`. Mapping its first byte to `1c000` places the reset code at file offset `2ce64`. This image independently constructs the mode, charge and voltage replies at `2545a`, `25590` and `2551a` and the corresponding events at `26060`, `24f70` and `266c0`. The status checks at `22cb0` and `24f44` allow 0, 1, 2, 3 and 255. The status setup at `25d68..25d94` stores `6a` in a driver object. The following replay traces that byte to the peripheral.

### Stock charge status bus

The [stock replay](../firmware/dygma/defy/rp2040/layout/rf_replies.py) executes the embedded radio application from the first use branch at `25d5a` with an empty allocator and simulated peripherals. The call at `27422` sets up TWIM1 at `40004000`. The driver uses P0.05 for SCL and P0.04 for SDA with pull ups and S0D1 drive (`60c`), 100 kbit/s (`01980000`) and address `0x6a`. A busy flag at `20003b18` leaves the peripheral and driver pointer clear. This I²C interface is separate from the scanner link on SPIS0.

Dygma publishes [scanner communications](https://github.com/Dygmalab/DefyCommunications/blob/55bbaa79a6f3451552faf760aeeae766f1cb07c7/src/device/keyScanner/CommunicationsKS.cpp), including calls to request voltage and charge status. That file delegates to separate battery and radio modules. The following offsets refer to the release scanner binary, not the Neuron HEX.

The setup at `25d96..25dd0` arms a 5,000 ms timer and starts at state 2. The replay supplies an idle driver after each request without simulating the initial transfers. States 2 through 8 queue register and value pairs in hexadecimal order of execution `06=70`, `06=70`, `05=44`, `04=79`, `02=8c`, `01=c8`, `00=c0`. State 9 requests a masked update at `26c4e` and its completion path sets the periodic flag at `26f68`. This is one simulated path through the state machine. It does not establish successful writes to physical hardware.

With the flag set, the idle driver at `265e0` requests the same masked update at RTC tick 163,840 but stays idle one tick earlier. Clearing the flag suppresses that request. Both cases rearm at tick 327,680. The test isolates the driver from other scheduled tasks at this boundary.

The timed operation at `265fa` sets up a masked update. Dispatch at `260c4` selects register zero, suspends the transfer, receives one byte and transmits register zero with bit seven set, preserving bits zero through six. The replay checks the DMA buffers and tasks at `2bbb2`, `2a4f2` and `2a710`. All 256 input bytes passed with each of two injected callback values (0 and 1). The test models peripheral completion and invokes the registered callback at `21e64`. It does not model an electrical fault or establish how the interrupt handler reports errors.

This proves a write path exists in the stock radio application. It does not identify the chip, establish what bit seven controls or measure timing on a real board. Keep the RP2040 monitor on the existing status queries. A read request to the coprocessor does not guarantee that its own power management leaves registers untouched.

### Who controls charging

A static trace of scanner 2.6.0 on 25 December found five battery request builders: `0021` voltage, `0022` status, `0025` mode, `0023` at `2d1c` and `0024` at `2da4`. The dispatch table at `21930` selects them with indices 19, 22, 18, 20 and 21. Requests are queued by storing an index beside the busy flag at `20001fe8`. The three battery functions at `13a40`, `13a5c` and `13a78` store 18, 19 and 22. None of the code found referencing that state stores 20 or 21, and the words `1401` and `1501` do not appear in the scanner region. Stock appears never to send `0023` or `0024`.

The embedded radio application writes the charger registers at startup and repeats the masked update every five seconds. That code runs on the nRF52820, which a KeyHoarder scanner install does not replace. The scanner only requests readings, and KeyHoarder requests the same three. This removes the RP2040 application as a source of charger commands on the traced paths. It does not identify the charger, verify its limits or rule out a separate GPIO role on the board.

### Stock charge transfer errors

A separate replay calls the stock TWIM1 handler at file offset `29998` with simulated peripheral events and byte counts. Successful transfers returned 1 to the driver. Address rejection, data rejection and overrun returned 2, 3 and 4 respectively. The replay exercises each error independently at six points and compares against a successful control. Five phases have three cases each. The status receive phase has three errors across five cache states and three voltage providers, bringing the total to 60 cases.

* On the first startup write, each error advanced the outer state from step 2 to 3. Both steps normally request the same bytes. When the completion was withheld, the outer state waited at RTC tick 3,276 and advanced at 3,277, about 100 ms. The driver still indicated a pending transfer. This does not demonstrate recovery from a stuck bus.
* On the timed update, a failed register selection still led to a read. When the read returned no bytes, the old buffer value `12` became `92` in the next write request. The control received `35` and requested `b5`. A failed final write still allowed the next poll. These are simulated requests, with no evidence that a physical device accepted the write.
* On the following status poll, rejecting the selector still allowed the receive step. A failed receive retained the previously supplied status pointer at `2000383c`. A successful receive with a changed status reached the notification path at `24f58`.

The [monitor](../firmware/dygma/defy/rp2040/src/power.rs) expires missing replies after three sampling periods. A reply carrying cached status looks fresh to the scanner. The replay enters the stock getter at `22ca6` after each of three receive errors with five initial cache states. The getter returned success and the previous value for 0 through 3 or 255 for an empty cache. This checks the getter, not the complete SPI reply or voltage sampling.

### Stock voltage providers

The [replay](../firmware/dygma/defy/rp2040/layout/rf_replies.py) executes registration at `25a9a..25d5a` and selects each of the three queued providers through `266da`. This cache test forces selection in the emulator. The physical provider on either half is unknown. The getter at `22ce4` fails without a provider. With one selected it returns that provider’s stored voltage. All 45 failed charge status receives left the previous voltage available. This tests separate caches, not independent power supplies or successful physical sampling.

| Getter | Sample handling | Observed behaviour |
| --- | --- | --- |
| `22910` | `2c142` | Raw 48,640 becomes 3,800 mV |
| `227ec` | `23c68` | Reads a little endian millivolt value |
| `228c0` | `22828` | Both callback paths set the event flag for each of 64 synthetic inputs from 0 to 63 |

The first two providers set the notification flag for changes of 51 mV in either direction and left it clear for 50 mV. The getter also updates the comparison baseline. Starting at 3,800 mV, samples of 3,830 and 3,860 mV triggered a notification on the second sample. Querying between samples returned 3,830 mV and suppressed the second notification. Missing events alone cannot establish a stale reading. The test checks the flag and stored value before packet transport. It injects sample bytes and does not measure calibration, conversion timing or current.

### Voltage provider selection and retries

Seven additional cases run the stock radio dispatcher at `25fec..260c4` and the TWIM1 interrupt handler at `29998` with simulated devices. The mode getter at `22d40` and event at `26018..26050` distinguish the providers.

| Order | Probe | Mode | Voltage register |
| --- | --- | --- | --- |
| First | Address `0x36`, register `0x21`, identity `0x4031` | 2 | `0x09` |
| Second | Address `0x55`, write `00 01 00`, check `0xffa5` and `0x0220` at registers `0x00` and `0x40` | 3 | `0x08` |
| Third | Fallback after both probes fail | 1 | Internal comparator |

With no response the dispatcher tried each address three times in order. Incorrect identities `0x4030` and `0x0221` also advanced selection. Matching replies and simulated status changes reached the ready state.

Twelve cases covered address rejection, data rejection and overrun for both I²C providers. After two failed receives a successful third sample changed the getter from 3,800 to 3,900 mV and queued a notification. Three failures left 3,800 mV available until the next service pass switched providers. The newly selected provider returned zero before its first sample in the simulation.

The [monitor](../firmware/dygma/defy/rp2040/src/power.rs) discards voltage history when a known mode changes. It retains charge status and waits for a valid voltage. Repeated reports of the same mode preserve the history. The [wired replay](../firmware/dygma/defy/rp2040/tests/wired.rs) verified the Neuron received an unavailable right level after a change from mode 2 to 3 and a zero sample. A fresh 3,900 mV sample gave 64%. The left stayed at 40% and both charge statuses remained available. The [USB report](../crates/config-protocol/src/lib.rs) omits the provider. These tests cannot identify the devices fitted to either half or establish electrical limits.

### Delayed voltage replies

The stock protocol identifies a reply by command. A request can still be outstanding when a provider change or end of charging invalidates its measurement. KeyHoarder consumes that voltage reply without adding it to the history or clearing a newer event. The next request accepts readings normally. This assumes ordered delivery. A late reply after another request with the same command cannot be distinguished by command alone.

After three missed refresh intervals the monitor hides the level for a previously identified provider. It remembers the last identity for comparison. Previously, losing mode 1 changed a steady 3,900 mV reading from 60% to 64%. A provider change still clears the history even after expiry. The [wired replay](../firmware/dygma/defy/rp2040/tests/wired.rs) changed providers during a voltage request and verified 60%, unavailable and 40% on the Neuron. The [RF replay](../firmware/dygma/defy/rp2040/tests/radio.rs) held the acknowledgement of the first percentage until after the provider change and the stale voltage reply. Both simulated pipes still sent the unavailable marker followed by the fresh percentage.

### Battery readings during handover

The [scanner replay](../firmware/dygma/defy/rp2040/tests/wired.rs) starts a voltage request on each half. Connecting the cable preserves the request. A radio restart before or after the connection clears the request and rejects the previous reply. A new mode query and fresh reading restore the level.

The [USB simulation](../firmware/dygma/defy/rp2040/src/board/tests/usb/restart.rs) restarts one coprocessor instead of answering the next voltage request. With immediate replies on the left, removing the cable at 1,800 ms delivered 40% over RF at 1,807 ms. The wired timeout at 1,849 ms cleared it. It remained unavailable at 5,500 ms because an unchanged percentage does not generate another level event.

The [Neuron](../crates/usb-composite/src/rf.rs) now clears the old level when RF takes over from an unplugged but still registered socket. The [input handler](../crates/dygma-connection/src/inputs.rs) ignores that socket’s pending disconnect if it is the next wired sample for the same half. Any other wired sample ends the exception. An RF disconnect while the cable owns the half also preserves its reading. The [USB checks](../firmware/dygma/defy/neuron-wireless/tests/usb/rf/mixed.rs) cover both directions and loss of the last link. The stock replay retains its original disconnect behaviour.

Twelve cases exercised both halves, three reply timings and restart with and without the cable. Each started at 64%, recovered to 40%, cleared the affected side on a later RF outage and restored 40% after reconnecting. The other side held at 64%. Two taps each produced a press and release. These tests use simulated peripherals.

### Recovering a lost battery level

A steady voltage can leave the percentage unknown indefinitely if the first RF report is lost. The [Neuron](../crates/usb-composite/src/rf.rs) requests the affected half’s level after 100 ms if RF takes over from a cable. Each half remembers its wired connection until the first successful RF handshake, even if the socket registration expires before then. It can request it once more at least a second later. Requests wait for an empty transmit queue during normal processing. They add no wakeups or periodic polling. A level report, including a batched reading or an explicit unavailable value, stops retries. So does a cable return or loss of the RF session. Subsequent radio outages do not arm retries. A new cable connection allows another handover.

The [USB simulation](../firmware/dygma/defy/rp2040/src/board/tests/usb/restart.rs) kept the percentage at 64% across three bus timings on each half. RF was available immediately or 260 ms after unplugging. With zero, one or two lost reports the reading returned within 60, 450 or 1,500 ms of RF availability respectively. Losing all three left the level unknown after four seconds with exactly two requests. The simulated key press and release each arrived within 20 ms. The [cancellation checks](../firmware/dygma/defy/rp2040/src/board/tests/usb/backlog.rs) cover both halves.

In 48 single half cases a later radio outage lost another reading without causing a new request. Another 48 sessions unplugged both halves twice, reversing the loss pattern on the second cycle. Each half issued at most two requests per cycle regardless of the other half’s timing and loss count.

### Starting directly on RF

When a half starts without a cable the Neuron waits one second after the first KeyHoarder handshake before requesting a missing percentage. It can request it once more a second later. A 100 ms delay caused an extra transfer while a [scanner was restarting](../firmware/dygma/defy/neuron-wireless/tests/usb/rf/scanners.rs) in the short outage replay. The longer initial delay avoids that particular timing. [Later outages](#key-release-during-synchronisation) can still coincide with a request. A valid level is applied as soon as it arrives. The [stock handshake replay](../firmware/dygma/defy/neuron-wireless/tests/usb/rf/mixed.rs) checks that neither half receives the extra queries when the KeyHoarder handshake is absent. Reconnecting the radio alone does not restart this sequence.

With the original behaviour, both percentages remained unknown after four simulated seconds when the left lost one report and the right lost two. The [cold start test](../firmware/dygma/defy/rp2040/src/board/tests/usb/restart.rs) now covers five loss patterns at three bus timings. A key press and release on each half arrived within 20 ms during the request windows. Three consecutive losses left only the affected level unknown. The [cancellation test](../firmware/dygma/defy/rp2040/src/board/tests/usb/backlog.rs) covers a batched percentage, an explicit unavailable value and connecting the cable before either request on each half, both at startup and after unplugging.

### Stock comparator fallback

The [radio replay](../firmware/dygma/defy/rp2040/layout/rf_replies.py) runs the comparator setup at `259f6..25a2e`, the service path starting at `25f9e` and the interrupt at `29490`. It supplies simulated comparison results and ready events. Across 129 cases the driver selected input 1 and started with reference selector 2. It decreased both threshold fields together from 63 until a high result or zero. A high result at the first threshold switched to selector 4 and restarted at 63. The conversion used the 2,400 scale for selector 2 and 3,180 for selector 4. The getter matched the event in every case.

One case delayed the first ready interrupt by 3,072 steps of 32 RTC ticks each. The driver kept the first measurement pending. After release it switched references and returned 3,785 mV at threshold 50. These synthetic inputs establish the software sequence only. They cannot measure the divider, cell voltage or radio supply on a physical half.

### Before the ordinary scanner loop

1. The startup copy descriptor at `1234` maps file byte `35647` (value 1) to `200015bf`. After communications setup at `1450`, the call at `1454` enters `14bb8`. The initial flag runs the state machine at `146dc` with table `21a14`, servicing the transport between steps.
2. State 0 waits up to 100 ms for transport presence. If absent it clears the queues and exits at `14b3c`. Loss of presence also exits at `14726`. The probe at `1300c` accepts a second returned byte from 1 through 254.
3. States 1 and 2 queue separate single byte B and I requests at `1478c` and `147c4`. A 250 ms timer starts when B is queued. State 3 at `147f6` expects 44 bytes. At `14b8e` the scanner compares the little endian word at reply offset 12 against `00010300`. A match, timeout or unexpected nonzero reply length takes state 17, which queues F at `14742`. State 18 waits for transmit drain then clears the link at `14770`. No image is sent on this path.
4. A different version takes state 7 at `14a82`, entering an update path which includes an erase request, a 28 byte descriptor at `149be` and image blocks of up to 64 bytes at `14894..14924`. An incompatible version should stop a diagnostic. This path is outside the monitor.
5. The framed application sequence starts separately at `137c4..13834`. Queue entries 1, 2 and 3 construct empty commands `0001`, `0004` and `0005` at `2384`, `2494` and `251c`. The expected replies are `8001` with byte 1, `8004` with six bytes and `8005` with eight bytes. Follow `1340a`, `13704`, `133cc`, `136ca`, `13394` and `136d0`. The embedded application constructs the first reply at `253ea..25410`. These are separate from both the loader exchange and the three battery requests.

### Historical RF loader replay

The [offline replay](../firmware/dygma/defy/rp2040/layout/rf_boot.py) runs Dygma's [RF loader 1.0.0](https://github.com/Dygmalab/Firmware-release/blob/acab66fdeed2367979a9b135a3bbebcca73bcc74/Defy/rf_bootloader_1.0.0.hex) from the same revision as the [half loader](defy-halves.md). It starts at state 1 with a simulated clock and receive buffers. It executes the loader transport setup at `3af4e..3b0d4`, which clears P0.16 and allocates four 67 byte rings. The replay injects received bytes into the second ring and runs the loader read and dispatch code from `3a73c`. It does not simulate the electrical exchange. It supplies the memory layout and a reconstructed 28 byte seal for the embedded application above. The installed loader revision is unknown.

* The sealed monitor sends six distinct requests. The startup and refresh replays compare their bytes with the loader test inputs. The loader rejected all eight nonempty prefixes of each request at all 67 ring offsets. It left the command window at tick 9,830 in all 3,216 cases and in another 67 runs with the complete sequence. This tests dispatch after reception. It cannot establish that a request sent during loader startup reaches the radio application.
* With the link present or absent and no commands, the loader stayed in state 2 at 9,829 RTC ticks and entered state 4 at 9,830. Begin (`B`) held it in state 3 past that deadline. Finish (`F`) after a matching Info reply took it to state 4.
* The replay stops at `394c4`, before the MBR service call to forward interrupts to `1000` (command 6 in the SDK's `nrf_mbr.h`). This leaves the actual start of the application at `1c000` unverified.
* The full validator at `399a0` rejected damage to either the program or its seal. Info (`I`) still returned version `00010300` with a damaged program and intact seal. Feeding these 44 bytes to the 2.6.0 scanner at file offset `14b8e` selected Finish. With a damaged seal, the version became `ffffffff` and the scanner selected state 7. The replay stops before any update.

The [stock application replay](../firmware/dygma/defy/rp2040/layout/rf_replies.py) executes file offsets `273b8..27404` with a synthetic transmit queue. At `273f4` the application selects command `4001`. The calls to `21e20` and `24e30` append an empty eight byte frame when at least eight bytes are free. With less space the original queue is unchanged. All 257 free space values at three queue positions passed. This isolated block does not establish when execution reaches it, whether the chip signals GPIO 24 or whether the installed application matches the bundled version.

The same replay feeds that queue into `264da..26570`. The SPI buffer receives length 10, status 3 and the original frame. The pending byte at offset `2e` is set. With signalling enabled and the pin configured in mode 2, transport state 2 writes the pin mask to OUTSET at `27068`. State 1 defers the signal. Running `28f7c` then advances state 1 to 2 and writes OUTSET for pending data or OUTCLR for an empty queue. All 48 combinations of queue position, contents, transport state, enable flag and pin mode passed. The test injects the transport state. The ready pin number comes from the bundled radio application.

With the GPIO driver initialised and the pin free, the radio code at `2cd0a..2cd2c` passes `0210` to `2a954`. It configures P0.16 in output mode, writes bit 16 to OUTCLR and enables signalling. The initial SPI buffer at `2cdb6..2cdf0` contains `02 82`. This is the radio processor's pin, distinct from RP2040 GPIO 16. The two processors' firmware configurations alone cannot prove continuity between P0.16 and RP2040 GPIO 24.

For 24 queued cases the replay follows the callback pointers at `29ecc` and `29ed0`. It stops at `29bc6` before programming the peripheral and supplies the armed callback separately. With signalling enabled and the pin in output mode, completion clears ready at `29fa0`. A status exchange leaves unread data pending, prepares `02 85` and raises ready again when armed. A read request `02 02` swaps the buffers at `2a30a`, clears the pending flag and signals the armed payload. After the payload transfer, an empty queue prepares `02 82` and leaves ready low. In 12 cases another restart frame arrived before the payload completed. The radio prepared `02 85`, signalled again and delivered the second frame before returning to idle. No physical signal width, interrupt ordering or installed chip version was measured.

The Rust startup sequence lets the board specify a quiet interval and a reply timeout. It resumes on a deadline, a reply or space in the transport queue. Only accepted requests start a reply timer. A timeout stops the sequence without retries or loader commands. The timings in the tests are synthetic. Measure the delay to the first valid application reply on both cold and warm starts before choosing board values.

### SPI register comparison

The [stock replay](../firmware/dygma/defy/rp2040/layout/rf_replies.py) executes the RP2040 setup at file offsets `15624` and `1628c`, then feeds each descriptor to `44c0`. It skips the clock divider call and applies the XOR write at `4530` to both possible prior formats. With a simulated divider of 11 the radio finishes at `0b07` and the Neuron at `0b87`. The difference is [SSPCR0 bit 7](https://raw.githubusercontent.com/raspberrypi/pico-sdk/master/src/rp2040/hardware_regs/include/hardware/regs/spi.h). Both use eight bits with the clock idle low. The old mixed image failed the mode check on its first radio selection.

The [historical loader](../firmware/dygma/defy/rp2040/layout/rf_boot.py) at address `3add8..3af4e` and the embedded application at scanner file offsets `2cb30..2cd0a` both configure SPIS0 at `40003000`. The application still selects mode 0 after the second format call at `2ccfe`. Both set DEF and ORC to `ff`. With the simulated driver already busy the application leaves the SPI and GPIO register pages untouched. [Dygma identifies the gateway as an nRF52820](https://dygma.com/blogs/product-development/how-we-made-the-defy-wireless-bluetooth-rf-usb). The register interpretation uses the nRF52820 header bundled with the vendor SDK.

The table pairs the two firmware configurations by function. It does not establish electrical continuity or identify physical test pads.

| Signal | RP2040 GPIO | Radio GPIO |
| --- | --- | --- |
| Clock | 22 | P0.15 |
| Radio to scanner | 20 | P0.07 |
| Scanner to radio | 23 | P0.20 |
| Radio select, active low | 18 | P0.17 |
| Application ready | 24 | P0.16 |

### Powered radio bus isolation

[Dygma identifies the RF gateway](https://dygma.com/blogs/product-development/how-we-made-the-defy-wireless-bluetooth-rf-usb) as an nRF52820. [Nordic’s SPIS specification](https://docs.nordicsemi.com/r/bundle/ps_nrf52820/page/spis.html) specifies high impedance on MISO when the peripheral is enabled and CSN is high. When disabled, the GPIO configuration controls the pin.

Starting with SPIS disabled, the loader and application replays record all writes to the SPIS and GPIO pages. Both set P0.07, P0.20, P0.17 and P0.15 as inputs before assigning SPIS pins and enabling SPIS0. The busy application path writes neither page. This checks the selected code paths on a powered chip. It does not demonstrate that CSN stays high at reset, that an unpowered radio releases the signal or that all board components are isolated.

[Dygma’s recovery procedure for an unresponsive half](https://support.dygma.com/hc/en-us/articles/28094167317405-One-half-of-my-keyboard-doesn-t-turn-on) uses a wired side loader update and physical confirmation on each half before normal firmware installation. It does not document independent recovery of the nRF52820. Do not treat it as evidence that a failed radio loader is recoverable.

### Pins and remaining checks

The RP2040 configuration at `15624..1566e` shares the SPI bus set up at `1402..1420` on GPIO 20, 22 and 23. It requests 2 MHz with format bytes `01 01`. The Neuron uses `02 01` at the same rate. GPIO 18 is chip select, initially high at `3164..31aa`, asserted low at `31de` and released at `320c`. The word `01021801` enables a separate GPIO 24 input, with pull down and rising edge configuration through `12c1a..12c42`, `3c60`, `3cba` and table `20db8`. The link checks for a high level at `123f4..12408` and also has a timed fallback. A configured edge does not prove a working interrupt handler.

GPIO 17 is sampled with a pull up into `2000b6d8` at `becc..bede`. No use of that sample as a power gate was established. GPIO 25 selects the hand. The traced RP2040 GPIO initialisation calls do not establish a role for GPIO 16 or 26 through 29. They do not prove those pins are electrically unused. No dedicated power enable or reset sequence can be inferred from the startup check.

The [S140 comparison on the Neuron](neuron-flash.md#s140-comparison) provides no information about the separate radio chips in the halves. Before considering activation, verify chip select isolation, idle levels, power rails and boot timing on both board revisions. Observe a stock cold start and an RP2040 restart with the other processor powered. Distinguish loader responses from the framed application exchange and verify independent recovery for both processors. The separate coprocessor loader, installed versions and charger behaviour have not been inspected on hardware.

### Defy service loader validation

The [Sides loader Defy archive](https://support.dygma.com/hc/en-us/article_attachments/28275820222877) linked in [Dygma’s recovery guide](https://support.dygma.com/hc/en-us/articles/28094167317405-One-half-of-my-keyboard-doesn-t-turn-on) contains a separate RP2040 loader inside the version 0.1.1 scanner updater. The [replay](../firmware/dygma/defy/rp2040/layout/replay.py) checks SHA256 `417373f0b95723725dea3fc69fe90fb138c9a0d71d3b3e42fb3187656f7f4feb` of that updater. It maps bytes from offset `0x184c8` at the RP2040 flash base and enters the validation routine at offset `0x5d0`. The historical UF2 uses `0x610`. Both runs supply the CRC32 results for the requested memory ranges and skip diagnostic logging.

With the ZIP stored outside the checkout and the [dock recovery catalogue](neuron-flash.md#dock-scanner-recovery) built, run this offline check in the development shell.

```sh
uv run firmware/dygma/defy/rp2040/layout/replay.py --service-loader "$archive" "$packages"/scanner.{stock,wired,shared-spi,dock}
```

On 25 December both validation routines accepted stock 2.6.0, wired, battery and combined packages after all 28 header bytes were present. The service replay tried 257 prefix lengths per package and rejected an erased header, a damaged header and three damaged program locations. The historical test now flips the final byte inside the declared program. With stock the program ends at byte 220,900 exclusive, while full readback covers 221,184 bytes. The final padding is outside that CRC.

This checks image acceptance only. It does not identify the loader installed on either physical half or prove recovery from a failed loader update. The [published hardware description](https://dygma.com/blogs/product-development/how-we-made-the-defy-wireless-bluetooth-rf-usb) distinguishes the scanner from the Nordic radio. No independent radio recovery was demonstrated.

## Hardware verification before an RF trial

1. With the switches off and both cables fitted, use `--identify` and `--half-links` on the KeyHoarder configuration interface. Compare repeated samples for increasing transfer counts, new handshakes, expiries, rejected transfers and overflow. This checks the cable path only. A USB product ID cannot identify the two board revisions.
2. Ask Dygma to identify both revisions from the order or serial number and confirm the electrical limits and recovery procedure below. Keep any identifiers private. No need to open the keyboard for this enquiry.
3. For any unanswered electrical questions, use a matching instrumented board with stock firmware. Capture radio supply and current, ready on GPIO 24, selects on 18, 19 and 21, and SPI on 20, 22 and 23 during cold power up and scanner reset with the radio already powered. Compare against the supported limits. Confirm inactive devices release the bus using the circuit specification or electrical measurements. A digital trace alone cannot prove high impedance.
4. Check how to recover each processor if its application never starts. A successful scanner return through the Neuron does not test the separate radio loader. Rehearse any destructive recovery on a spare. Keep the combined image offline until the installer can verify and restore all 13 pages.
5. Start with a cabled status read on one side once the above checks pass. Compare the readings against stock and a voltage reference before relying on percentages. Check RF typing, key release, lighting and idle current with the Neuron on USB, then repeat with the [Neuron docked for Bluetooth](https://support.dygma.com/hc/en-us/articles/22674044372381-How-to-switch-between-wired-RF-and-Bluetooth).

Suggested support enquiry

> Can you identify the left and right PCB revisions of my wireless Defy from the order or serial number? What are the radio supply limits and startup times on USB and battery power? Is the radio SPI output high impedance when deselected, including during reset or with its supply off? Does the charger enforce current, voltage and temperature limits independently of the scanner application? Can I recover each half’s RP2040 and radio separately through the cables if either application fails to start, without opening the case? A schematic or timing diagram would help.
