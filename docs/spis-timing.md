# Defy 2.6.0 reset and SPI timing

**Offline result.** The normal half transaction path leaves an estimated 130.6 µs or more between CS assertions under the clock assumptions below. The two halves have independent clocks and can finish together. A positive hardware margin remains unverified.

See the [matched stock and Embassy comparison](spis-comparison.md) for interrupt entry through TASKS_RELEASE on both sockets.

## Registration after the first hardware trial

The [December trial](physical-recovery.md#first-wired-rust-trial) returned two zero side IDs on both warm and cold startup. The previous rearming benchmark seeded connected peers. The [registration replay](../keyboards/dygma/defy/neuron-wireless/examples/rearm/registration.rs) starts both ports without peers.

Run offline in the development shell with both pinned release files present.

```sh
cargo xtask rearm --registration
cargo xtask connection
```

| Check | Stock 2.6.0 | Rust wired path |
| --- | --- | --- |
| Pins | Constructor at `0x40BCC` selects mode 1 and the [v1.1 pins](spis.md#pins-and-line-settings) | Embassy PSEL and CONFIG agree on both sockets |
| Reset | Drives P0.28 and P0.29 low, submits both READY buffers, later returns the pins to inputs | Samples both inputs without driving them. Acquisition can finish on one socket while the other still has no response |
| First write | Both stock IRQ paths go from READY `82` to grant `80` and queue a 32 byte slot each | Both IRQ paths accept the same IS_ALIVE frames. The bridge advertises `85` and returns device 5 with valid CRC |
| Late CONNECTED | At 100 ms or later the stock side handler prioritises a retry, sends IS_ALIVE on the next turn and processes the retained reply on the following turn | Through 999 ms the bridge replies CONNECTED directly. At 1000 and 1001 ms it starts another probe |

The stock guest runs the reset and release blocks listed below, the constructor, reconstructed link objects and real listen and interrupt handlers. It supplies both ACQUIRED events before reset release. The separate [connection guest](../qemu/connection-guest/src/link.rs) compares the stock side handler at `0x4C08E` with its reference model in 16 cases across both sides, including 99,999 and 100,000 µs. The Rust wired bridge is exercised in the registration guest. These are selected routines with injected events. Elapsed time, CS edges, GPIO levels, EasyDMA and interrupt delivery are simulated. The cold reset width and actual first poll time remain unknown.

The released [half image](stock-half.md) runs its presence test at file offset `122F8` with mocked timer and SPI calls. It accepts second bytes 01 through FE and rejects 00 and FF. After a missed first poll the same half state waits while the timer reports pending at 999 ms and accepts READY when the timer reports expiry at 1000 ms. The harness supplies headers and commands. The half sender at `161A0` fills the device ID and CRC with queue operations stubbed. This does not run the entire half scheduler or establish the installed half version.

The original 273 registration cases comprise one stock run and 272 Rust runs. Each Rust group crosses both acquisition orders, both hand assignments, both reset inputs high or both low, and USB configured or unconfigured. Grants arrive at 0 and 1 ms.

* With and without an early missed poll, 192 schedules completed at reply delays of 0, 99, 100, 101, 299 or 999 ms. Another 64 schedules at 1000 or 1001 ms restarted probing. **All 256 published both side flags on the first valid IS_ALIVE**, before CONNECTED. The flags used by Focus for IDs 1 and 2 survived 999 ms of subsequent silence and cleared at 1000 ms.
* In 16 controls the first socket received polls but the half saw FF, while the second socket received no clocks. Both IDs stayed zero across four attempts a second apart. This reproduces the symptom by withholding signals. It does not establish the physical cause.

### Clock and reset follow up

The stock clock setup block at `0x3BCD6` writes zero to LFCLKSRC at `0x3BCDC`, verified against a redirected register initially set to one. [N2 requests the crystal](startup.md#clock-trace-in-qemu). The [trial clock code](../tools/xtask/patches/embassy-nrf-clock/trial_clock.rs) accepts a running crystal or RC source. The separate 216 case clock rehearsal reproduced the trial image and exercised scripted source states. A source selection write alone cannot tell us the active oscillator or pad ownership. XL1 shares P0.00 with SPIS1 MISO and XL2 shares P0.01 with SPIS2 SCK. Check this shared dependency before attributing the failure to the missing reset pulse or changing retry intervals.

The [diagnostic build](neuron-flash.md#second-wired-trial-with-spi-diagnostics) records clock state, reset levels, the first arm path, DMA activity, slot errors, first device, handshake and expiry. The read only command preserves the first observations through expiry. Missing IRQ, CRC and overflow controls run with SPI_DIAGNOSTICS=1. Keep GPIO inputs until the reset checks below are satisfied. Investigate the reboot stall separately.

### Internal RC and reset experiment

The registration command above runs the original 273 cases plus 144 startup variants. The [clock experiment](../keyboards/dygma/defy/neuron-wireless/examples/rearm/startup.rs) uses the nRF52833 PAC with a RAM register bank. The [reset experiment](../keyboards/dygma/defy/neuron-wireless/examples/rearm/registration.rs) uses Embassy Flex on redirected GPIO. Neither changes the application or the reviewed trial build.

| Additional QEMU cases | Signal model | Result |
| --- | --- | --- |
| 80 with RC and reset | Both SPI paths available after confirming RC | Both halves completed registration in all five clock states |
| 16 with RC alone | First poll missed, pins available on retry | Both registered at the retry |
| 16 with reset alone | Assumed crystal conflict on P0.00 and P0.01 | Both IDs stayed zero |
| 16 with reset alone | No pin conflict | Both registered |
| 16 with RC and reset | Independent loss of MISO on socket one and SCK on socket two | Both IDs stayed zero |

Each group varies socket order, hand assignment, USB configuration and sampled reset levels. CONNECTED arrives 99 ms after the probe in the successful variants. Clock state and missing signals are **model inputs**. The results show the protocol can work under those conditions. They cannot identify what happened on the installed board.

**Clock handoff.** The pinned Nordic SDK 17.1.0 in `official/NeuronWireless_defy/libraries/SDK` warns in `modules/nrfx/hal/nrf_clock.h` against LFCLKSTOP when LFCLK is stopped. Its `modules/nrfx/drivers/src/nrfx_clock.c` masks the interrupt, clears STARTED, requests stop and waits for stopped status. The anomaly 132 delay there targets nRF52832. The experiment uses the following conservative checks before RTC initialisation.

1. Refuse an active watchdog or shared ownership. These are scripted inputs. Hardware ownership would need independent evidence covering S140, RF, RTC and calibration users.
2. Start RC directly when stopped and unrequested. Reuse running RC only if LFCLKRUN, LFCLKSTAT, LFCLKSRC and LFCLKSRCCOPY agree. Wait for a pending start to run before attempting a stop.
3. For inherited crystal or temporary RC with crystal requested, request stop and wait for both running and requested bits to clear before writing RC. Clear the stale event, start and require a fresh event, matching source fields and a second successful status check.
4. Bound each wait to 256 scripted polls. Eleven fault controls cover ownership, watchdog, unsupported source, stuck start or stop, stale event, bad source or copy, lost clock and a late response. Success on the last poll is also checked. These counts establish control flow only. A hardware implementation still needs calibrated delays, RTC progress checks and a recovery path on timeout.

**Reset handoff.** Preload both output latches low before enabling outputs. Arm both sockets independently. The simulated second grant arrives at 1 ms for high sampled inputs or 50 ms for low sampled inputs. Both outputs remain low until both CS lines are idle and both READY transfers pass checks. Injected faults on either port block release for missing RELEASE, pending END, occupied semaphore, disabled END interrupt, bad DMA lengths or pointers and incorrect READY status. Release P0.28 then P0.29 as inputs without pulls. The additional barrier goes beyond stock submission order. Neither simulated delay specifies the stock reset pulse.

The guest observes task writes in RAM and injects semaphore and interrupt transitions. A hardware implementation must record each RELEASE in software, avoid inspecting DMA buffers in use, handle a permanently missing second grant and confirm the board routing before driving either pin.

## Cold startup

Use [the v1.1 map and pinned sources](spis.md#reset-and-startup-order). These are absolute Thumb addresses in the pinned `Wireless_neuron.hex`.

| Stock path | Observation |
| --- | --- |
| `0x3E77A..0x3E79E` | Configure P0.28 then P0.29 as outputs. Clear the two output bits in that order. |
| `0x3E7E4` → `0x4BE2C` | After the watchdog wrapper call, initialise communications. Calls at `0x4BE9C` and `0x4BEA2` initialise SPIS1 then SPIS2. Both request READY before RF initialisation. |
| `0x3E7EC` → `0x4AFA8` | [Runtime setup](https://github.com/Dygmalab/Kaleidoscope-Dygma/blob/9b1fc45010916327337cd3275094ed904bab3cbd/src/kaleidoscope/Runtime.cpp#L29-L35) runs the setup hooks before device setup. Their execution contributes to the low interval. |
| `0x4AFB2` → `0x443C4` | Calls at `0x443C8` and `0x443CE` release P0.28 then P0.29 to inputs without pulls, before scanner setup and HID begin. |
| `0x441FA..0x4422C` | The separate explicit reset helper uses 10 ms low and a 50 ms wait after release. These are not cold startup timings. |

In Nordic SDK 17.1.0 `modules/nrfx/drivers/src/nrfx_spis.c` lines 332 to 342, 413 to 419 and 444 to 457, submitting buffers requests ACQUIRE. The ACQUIRED interrupt sets the pointers, triggers RELEASE and reports completion. The startup calls establish submission order. There is no explicit barrier proving both releases have finished before the halves leave reset.

### Rust reset policy

Keep P0.28 and P0.29 as inputs without pulls until the PCB, pulls, supply and reset routing are known. No reset pulse is implemented. High input readings alone cannot establish that either SPIS port is ready.

For a future authorised implementation, preload both output latches low before switching either pin to output. Keep both low while starting both ports. Release both to inputs without pulls in numbered order only after both have independently issued RELEASE with the expected READY buffers and idle CS. Never drive either line high. A failed or delayed second arm must not count as success. Define the failure and recovery path before enabling outputs.

In [Embassy nRF 0.11.0](https://docs.rs/embassy-nrf/0.11.0/src/embassy_nrf/spis.rs.html), `async_inner_from_ram` can yield while acquiring the semaphore. A first poll returning Pending does not establish readiness. In the [socket tests](../keyboards/dygma/defy/neuron-wireless/tests/usb/sockets.rs), either mock can stall there while the other has READY prepared. This tests the ordering assumption only.

The [Nordic semaphore](https://docs.nordicsemi.com/r/bundle/ps_nrf52833/page/spis.html) allows SPIS to acquire the buffers after TASKS_RELEASE. In the application built at `0bed547`, the shared driver clears END at `0x2EA16` and writes TASKS_RELEASE at `0x2EA1C`. For future instrumentation use an explicit indication after the store for each port. While both halves are held and CS is idle, cross check READY length 2, RX capacity 130, expected RAM pointers, END clear, END interrupt enabled and semaphore free. Neither ACQUIRED nor a free semaphore by itself proves this sequence. Keep active DMA buffers pinned and untouched.

## Minimum interval on the normal half path

Use [the pinned half image and file offset convention](stock-half.md#reproduce-the-trace). The short answer depends on a divider search inside each fresh bus acquisition.

1. Close at `31FC` sets CS high via `3210`, unlocks via `321E` → `3BC4` → `4578` and clears the open flag at `3224`.
2. A fresh open at `31B8` takes the unlocked path through `31D0` → `3BBC` → `44C0` → `44EE` → `B450`. It programs the divider before lowering CS via `31E2`. This path does not apply between a header and its body under one CS.
3. With 48 MHz peripheral clock, 2 MHz requested and prescale 2, `B4B8..B4C6` tests integer division of 48,000,000 by `2 × n` for n from 255 down to 11 inclusive. The quotient at 12 equals the request and continues. The quotient at 11 exceeds it and exits. That is 245 calls to `9488` and 244 loop backs.
4. Count seven caller instructions plus fourteen on the clean divider path `9488..94A2`, with three extra instructions at `B4B2..B4B6` for each continuation. This gives 5,877 instructions. With [RP2040 Table 82](https://datasheets.raspberrypi.com/rp2040/rp2040-datasheet.pdf#page=73), add two cycles per BL, one for the literal load, three for the three unconditional branches, one for BX and one per taken BLS. At zero wait states this is `244 × 32 + 28 = 7,836` cycles.
5. At 60 MHz this loop alone takes **130.6 µs**, or 8,358 whole cycles on the [64 MHz Neuron](https://www.nordicsemi.com/Products/nRF52833). Other work and stalls can lengthen this interval. Recheck for different clocks, binary versions, failed closes and alternative acquisition paths. There is no corresponding spacing guarantee across the two ports.

## Coincident completions

The [ARM replay](../keyboards/dygma/defy/neuron-wireless/examples/spis-replay.rs) runs the Rust bridge in QEMU with synthetic sockets and a configured USB event sink. Both requests complete on the same poll. Each marker counts **executed guest instructions**, including mock copies and marker overhead. Arm means entering the next mock exchange. Finish includes the buffered report work. The longest gap compares successive pending checks on the same mock within this poll. It omits the time after the last check until the executor returns.

| Input per half | First arm | Second arm | Finish | Longest gap | Checks per port |
| --- | ---: | ---: | ---: | ---: | ---: |
| Status poll | 439 | 882 | 1,474 | 840 | 2 |
| One key slot | 650 | 1,304 | 5,729 | 2,840 | 3 |
| Four alternating press and release slots | 974 | 1,952 | 17,893 | 3,161 | 9 |
| Four slots with 28 byte payloads | 974 | 1,952 | 10,309 | 2,162 | 9 |
| Four alternating full matrix and empty slots | 974 | 1,952 | 50,738 | 4,014 | 27 |

At `4e4543a`, [Bridge::run](../keyboards/dygma/defy/neuron-wireless/src/wired.rs) checks both sockets between slots, after every 16 held positions during slot processing and after the eighth slot before yielding to USB. It checks again after progress on a header, with a limit of nine outer rounds per turn. The extra checks reduced the longest simulated dense gap from 7,948 instructions at `faeeaef` to 4,016. Total dense work increased from 46,034 to 50,868. The matrix snapshot is stable during a scan. Only link processing runs inside the scan, so an arriving packet cannot split one report.

## Staggered arrivals and USB contention

The [staggered replay](../keyboards/dygma/defy/neuron-wireless/examples/spis-replay/contention.rs) runs the real bridge and Embassy USB futures in order on one simulated executor. Both halves have a send grant. The leading half sends four alternating press and release slots. A second half with a single key slot becomes ready immediately after one of its checks. Count from the arrival marker before returning Pending to the next exchange on that socket. This includes the remainder of the scan or USB turn, unlike measuring from the time software notices completion. The timestamps are synthetic and the executor is manually polled.

Each socket leads in turn. Sweep all five checks for one bit pressed or all nine for a full half matrix. At the last check repeat with a burst of 64 newline commands in one CDC packet and with the same burst while HID IN cannot accept reports. The [mock endpoints](../keyboards/dygma/defy/neuron-wireless/examples/spis-replay/usb.rs) accept other transfers immediately. The mock starts with the application configured. At `43ce5ba` two more cases combine CDC and writable HID with one or eight immediately ready HID report descriptor reads on endpoint zero (EP0).

| Leading socket | Matrix | Largest wait during scanning | HID only | CDC and HID | CDC with HID blocked | CDC and HID plus one read | CDC and HID plus eight reads |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | One bit | 2,807 | 1,653 | 1,850 | 1,832 | 2,355 | 2,355 |
| 1 | Full half | 4,656 | 1,653 | 1,850 | 1,832 | 2,355 | 2,355 |
| 2 | One bit | 3,759 | 1,652 | 1,849 | 1,831 | 2,354 | 2,354 |
| 2 | Full half | 3,991 | 1,652 | 1,849 | 1,831 | 2,354 | 2,354 |

At `faeeaef` the largest wait across the USB turn was 13,572 instructions. CDC could drain a complete command burst and HID could drain the pending queue before returning. [CDC](../keyboards/dygma/defy/neuron-wireless/src/cdc.rs) now yields after each reply and at packet boundaries. [HID](../keyboards/dygma/defy/neuron-wireless/src/lib.rs) yields after each write. This limits immediately ready work in the application. Synchronous DMA duration remains unbounded. In the locked [nRF USB driver](https://docs.rs/embassy-nrf/0.11.0/src/embassy_nrf/usb/mod.rs.html) lines 500 to 596, waiting for endpoint readiness is asynchronous. Once DMA starts, the driver spins on ENDEPOUT or ENDEPIN. USB priority 2 also precedes SPIS priority 6.

The [combined host test](../keyboards/dygma/defy/neuron-wireless/tests/usb/sockets.rs) blocks HID while sending 50 staggered transitions and fragmented Focus queries. Previously an obsolete P press could still be waiting outside the cleared queue. On saturation the HID sender now invalidates that pending write without discarding the CDC parser. Packets already submitted to USB cannot be withdrawn. Overflow can still lose short taps. The [larger queue](spis-comparison.md#hid-queue-and-pending-writes) now preserves all 50 transitions and independent timeout releases. A separate test forces overflow while Ctrl and P overlap.

### Control transfers and suspend

Embassy USB 0.6.0 loops over bus events and SETUP requests in `run_until_suspend`. Before yielding, an immediately ready control pipe completed eight reads in one poll. The [new replay](#yielding-between-control-requests) checks 236 bytes in the first poll and all 1,888 bytes across eight polls.

The [host tests](../keyboards/dygma/defy/neuron-wireless/tests/usb/sockets.rs) pause the 236 byte descriptor after its first 64 byte packet. Both sockets rearm, Ctrl+P reaches HID and Focus replies while EP0 waits. The final packet completes the descriptor before the queued LED request runs. Another test suspends with a blocked HID write and partial Focus command. A tap during suspend disappears. Resume sends four release reports, then the next scan restores only the held Ctrl. The parser starts fresh.

In `embassy-nrf` 0.11.0, USB driver lines 644 to 713, EP0 IN calls `write_dma` before waiting asynchronously for DATADONE. EP0 OUT waits for DATADONE before `read_dma`. One successful descriptor read needs four IN transfers of 64, 64, 64 and 44 bytes. Each synchronous wait holds the executor until its DMA event, with no software timeout. Pending DATADONE allows socket polling, even though the IN path wakes itself. Keep the active control future intact. A yield between requests cannot shorten an individual spin.

**Budget interpretation.** At a hypothetical two cycles per instruction the largest staggered wait of 4,656 instructions would cost 9,312 cycles. At one cycle per instruction it would leave 3,702 cycles of the conditional 8,358 cycle interval. Neither assumption establishes hardware latency or a worst case bound.

The staggered replay omits real SPI registers, IRQ delivery, the USB driver, RTC reads, DMA contention, flash stalls and peripheral acceptance time. A hardware result needs, per socket, the next falling CS timestamp minus the time the new buffers become available. Record minimum slack over both sockets with staggered and coincident traffic under USB load. Account for setup time and measurement uncertainty. Check external CS counts against successful transfers because an ignored CS can return DEF without an END notification. No such observations exist yet.

### USB reset and interrupted control transfers

At `93a29f3`, the [host mock](../keyboards/dygma/defy/neuron-wireless/tests/usb/support.rs) models the packet waits in `embassy-nrf` 0.11.0. A ready packet completes first. While a packet is pending, a USB reset or a new SETUP returns `EndpointError::Disabled` and leaves the interrupting request available to Embassy. In `embassy-usb` 0.6.0, both control handlers return on a data error without acknowledging or stalling the aborted request.

The [socket tests](../keyboards/dygma/defy/neuron-wireless/tests/usb/sockets.rs) exercise six interruption points for each event. They pause a descriptor read after 64, 128 or 192 bytes, pause before a valid LED or raw HID write, or stop after the first 64 bytes of a deliberately oversized 65 byte raw write. Valid HID outputs fit in one packet. Both simulated sockets receive staggered key input and rearm throughout.

| Event | Observed on the simulated host |
| --- | --- |
| Replacement SETUP | Only the requested 18 byte device descriptor arrives. LED and raw output stay unchanged. The fragmented Focus query completes and the next LED write succeeds. |
| USB reset | LED, raw output, pending HID and partial Focus state clear. Both halves stay connected. Address and configuration alone restore USB. Four release reports precede the rescan of held Ctrl. |
| Reset with immediate address and configuration | A thirteenth case interrupts the descriptor after 192 bytes with CDC and HID blocked. Both send grants survive. The stale reply disappears. The rescan reports Ctrl then Ctrl+P, followed by staggered releases. |

Run `cargo test --locked --test usb sockets::` to repeat. These are host checks of the Embassy futures. The QEMU counts exclude these cases. USB bus reset leaves the Neuron running. Power loss during a pending packet, interrupt timing and physical DMA completion remain unverified.

### USB power loss with both sockets active

The [host tests](../keyboards/dygma/defy/neuron-wireless/tests/usb/sockets.rs) assume that the MCU and both halves keep running when VBUS falls. Board power retention is unverified. The [mock](../keyboards/dygma/defy/neuron-wireless/tests/usb/support.rs) separates the physical level from the last level sampled by the USB bus. It blocks normal endpoint traffic while power is absent and uses manual executor polls. It does not simulate power circuitry or IRQ latency.

The original hardware detector in `embassy-nrf` 0.11.0 (`usb/vbus_detect.rs`) clears USBREMOVED and wakes the bus and power waiters. In `usb/mod.rs` lines 233 to 288, the bus checks reset before comparing VBUS with its cached level. Lines 645 to 711 check packet completion, reset and SETUP during EP0 data, without reading VBUS. IN wakes itself while waiting. OUT waits for an EP0 wake. In `embassy-usb` 0.6.0, `run_until_suspend` awaits the control handler before polling the bus again. Even repeated polls can therefore miss an entire outage.

| Replay | Result |
| --- | --- |
| Power loss between requests | The bus notices removal and the application goes offline. Restoring power still requires configuration. |
| Six pending packets without an independent sample | The bus retains its old level and the application stays online. Restoring power alone leaves EP0 pending. A host reset breaks the wait and permits reconfiguration. |
| Missed outage followed by SETUP without reset | A synthetic host using the old endpoints receives a queued P tap and completes the old Focus command. This negative test deliberately omits the low sample. It does not predict normal host enumeration. |
| Six interruption points with each of reset and replacement SETUP after a low sample | All 12 cases keep both sockets armed. After fresh addressing and configuration, the four release reports precede held Ctrl. The P taps disappear, Focus starts fresh, a full descriptor read and LED write succeed and releasing Ctrl reaches the host. |

At `4729741`, [housekeeping](../keyboards/dygma/defy/neuron-wireless/src/main.rs) reads `POWER.USBREGSTATUS.VBUSDETECT` before each bridge tick. The loop waits 1 ms between iterations. A low sample while configured clears the [application session](../keyboards/dygma/defy/neuron-wireless/src/lib.rs), including queued input, LED and raw output state. The transport drops its pending writes and partial Focus command. A high sample cannot restore the session. A fresh configuration can. Packets already submitted to hardware cannot be recalled.

The safeguard leaves EP0 and SPI transfers intact. A pending EP0 packet still needs completion, reset or SETUP. Level sampling alone misses short outages. Synchronous DMA can still stall. The replay does not establish whether hardware will deliver a reset after power returns. The QEMU timing example omits the housekeeping loop. Run `cargo test --locked --test usb sockets::` for these host checks.

### Brief outages between samples

At `112a29d` the [CLOCK_POWER handler](../keyboards/dygma/defy/neuron-wireless/src/power.rs) owns the three USB power flags at priority 6. Chaining an observer ahead of Embassy's hardware detector would leave a window where removal could arrive after the observer read and before Embassy cleared the event. The single handler stores a boolean before clearing USBREMOVED and clears only the USB flags it observed. Repeated removals can coalesce. The boolean carries no other data.

The handler samples USBREGSTATUS after acknowledging the flags. It calls `SoftwareVbusDetect::detected` with the current level, then `ready` only when both VBUSDETECT and OUTPUTRDY are high. In the locked driver, `detected` wakes the bus and power waiters even when power has already returned. The bridge, housekeeping and USB share an executor task. The release ELF at `4e899f4` has CLOCK_POWER at `0x2E160`, the application and pullup stores at `0x2E17E` and `0x2E188`, then the removal clear at `0x2E18C`. Inspect with `llvm-objdump -d --disassemble-symbols=CLOCK_POWER target/thumbv7em-none-eabihf/release/dygma-neuron-wireless`. The installed interrupt route remains unverified. Keep S140 disabled.

The [USB task](../keyboards/dygma/defy/neuron-wireless/src/lib.rs) takes the latch before polling the device and again before CDC and HID run. This catches removals both before and during a control poll. A configuration callback clears older removals so a delayed housekeeping tick cannot invalidate that new session. Another removal after that callback invalidates it again. The existing level sample still handles sustained loss.

The [host replay](../keyboards/dygma/defy/neuron-wireless/tests/usb/sockets.rs) injects a low then high pulse and sets the same atomic flag. Both sockets rearm. Each of the six EP0 interruption points runs with a pending packet through reset and separately with repeated pulses followed by an immediate LED SETUP. No stale tap or Focus fragment survives. The unconfigured LED write is rejected. Further tests inject a pulse inside bus polling before blocked writes resume and before reset with immediate configuration. A second outage invalidates the fresh session. The missed outage test deliberately omits both detection paths.

These tests assume a powered MCU and halves. They do not exercise the physical interrupt, regulator or wake latency. A removal after the final latch check may overlap a write. No in progress DMA or control transfer is cancelled. EP0 still needs packet completion, reset or SETUP. The original latch replay added 17 guest instructions to each USB column. The staggered cases omit IRQ execution.

### USB startup and regulator readiness

In the locked `embassy-nrf` 0.11.0 driver, `usb/mod.rs` lines 189 to 226 wait first for USBD `EVENTCAUSE.READY`, then for regulator readiness. Only a successful regulator wait enables the pullup. The [interrupt handler](../keyboards/dygma/defy/neuron-wireless/src/power.rs) records removal before acknowledging the observed flags. The [shared power logic](../keyboards/dygma/defy/neuron-wireless/src/vbus.rs) uses the subsequent VBUSDETECT and OUTPUTRDY levels. A stale USBPWRRDY flag alone cannot authorise connection.

The [ARM power replay](../keyboards/dygma/defy/neuron-wireless/examples/spis-replay/power.rs) crosses all eight combinations of USBDETECTED, USBREMOVED and USBPWRRDY with four level combinations. It uses the real `SoftwareVbusDetect` and a registered waker. No flags leave the waiter asleep. Every nonempty combination wakes it. Absent VBUS returns an error even if OUTPUTRDY is high. Present VBUS without regulator readiness stays pending. Both high complete the wait. The replay also repeats the rapid reconnect sequence twice. These assertions run before the QEMU success marker and add no timing rows.

The [host startup tests](../keyboards/dygma/defy/neuron-wireless/tests/usb/sockets/startup.rs) run Embassy USB with a simulated bus and both SPI sockets. Both halves initially receive host status `[0, 0, 1, 0]`. Each run alternates the leading socket during startup. No HID input appears before configuration. The mock records one pullup write with stable power. After reset and configuration, the four release reports precede held Ctrl. Earlier P taps disappear. Descriptor reads, LED writes, Focus and the final release succeed.

| Simulated ordering | Result |
| --- | --- |
| USBD ready first, repeated combined flags with low OUTPUTRDY | The pullup waits for live regulator readiness. |
| Regulator ready first | The pullup waits for USBD READY. |
| Removal during either wait | The regulator wait can fail immediately. The earlier USBD wait still requires READY before software processes removal. A fresh attachment restarts enable. |
| Removal and return during the USBD wait | The latest regulator state replaces stale readiness. |
| Power returns after the regulator wait fails but before the bus checks VBUS | At `185f5aa` the cached and live levels both read high. The pullup stayed off until another detach. At `0087d30` the next bus poll sees the missed removal and the following poll sees the fresh attachment. |

`StartupVbus` records a failed wait in the USB task. It reports a disconnect independently of the application removal latch, then checks live power before retrying. This relies on the locked driver's sole `is_usb_detected` call in `Bus::poll` at line 278. Recheck that call order on upgrades. The host mock uses manual polls. QEMU checks the regulator waker separately. Neither exercises physical interrupts, the regulator, the pullup or actual time delays.

Repeat with `cargo test --locked --test usb sockets::startup` and the ARM replay below.

### Missing READY and pullup power loss

In `embassy-nrf` 0.11.0, `usb/mod.rs` lines 56 to 68 clear the aggregate USBEVENT interrupt and wake the bus task. Lines 192 to 211 check the separate EVENTCAUSE.READY flag on every enable poll. A lost wake can therefore recover when SPI or housekeeping polls the joined task. If the flag never appears, USB startup waits indefinitely. The [host replay](../keyboards/dygma/defy/neuron-wireless/tests/usb/sockets/startup.rs) withheld READY for 128 staggered batches, including removal, return and regulator readiness. Both sockets rearmed with no pullup writes. Setting READY without a USB wake let the next manual input poll finish startup. The test uses synthetic input batches without a time measurement.

Keep the enable future alive. Lines 846 to 867 bracket the wait with the nRF52833 erratum 187 workaround. The driver writes 3 to `0x4006ED14` before enabling USBD and restores 0 after READY. Dropping the future on timeout would skip that restoration. The driver's disable path only clears ENABLE. No automatic recovery from a permanently missing READY has been verified.

At `3f60241` the mock injected removal after regulator success in the same poll as the pullup write. A quick return could leave the cached bus level high and prevent another enable. At `4e899f4` the [startup guard](../keyboards/dygma/defy/neuron-wireless/src/vbus.rs) uses a separate [interrupt latch](../keyboards/dygma/defy/neuron-wireless/src/power.rs) so application session handling cannot consume that evidence.

| Removal timing | Replay outcome |
| --- | --- |
| Live check after the regulator reports success | Low power prevents the write. The next attachment starts a fresh enable. |
| After the final check with power staying low | One stale write is possible. The next bus level check reports removal. |
| After the final check with power returning immediately or before the next poll | The latch preserves the outage even when the live level is high again. A fresh enable waits for READY and stable power without another unplug. |

In the release ELF at `d843e30`, the driver path checks USBREGSTATUS at `0x2E70A`, pending USBREMOVED at `0x2E70E` and the latch at `0x2E718`. The conditional pullup write follows at `0x2E75C`. The first subsequent bus level check repeats those reads at `0x2F5A6`, `0x2F5AA` and `0x2F5B6`. The checks cannot make the write atomic. The mock distinguishes write attempts from writes with stable power. Physical line state remains unknown.

The [ARM replay](../keyboards/dygma/defy/neuron-wireless/examples/spis-replay/power.rs) also checks stale software readiness, a low level after success, a latched removal with power already back and a clean retry. The host tests verify enumeration and typing after recovery. Neither replay exercises physical USB registers.

### Repeated outages and delayed CLOCK_POWER

The [host mock](../keyboards/dygma/defy/neuron-wireless/tests/usb/support.rs) separates live USBREGSTATUS, pending power flags, the last status published by the interrupt and the driver's cached bus level. Multiple events accumulate before delivery. The [startup tests](../keyboards/dygma/defy/neuron-wireless/tests/usb/sockets/startup.rs) count new enable attempts inside each individual poll of the joined SPI and USB futures.

At `ea634fe` a delayed removal left the detector reporting power after the pullup check failed. The next bus poll reported removal, then reused the stale high level. Embassy can process immediately ready bus events in the same executor turn. With a finite supply of 64 immediate peripheral READY events, one poll entered enable 65 times, including the final attempt that waited. This exposes potential starvation under the simulated ordering. Actual peripheral timing is unknown.

The [retry guard](../keyboards/dygma/defy/neuron-wireless/src/vbus.rs) now requires both published and live VBUS after a failed enable. An uncleared USBREMOVED flag counts as absent power. A retry yields once after USBD READY. Enable can still begin before regulator readiness. If the detector already reported success but live OUTPUTRDY is low, the task waits for readiness or removal without cycling USBD. The locked software detector retains its registered power waker. Recheck that behaviour on upgrades.

| Replay at `d843e30` | Result |
| --- | --- |
| Same 64 immediate READY budget | Peak of one new enable per poll. No pullup write during the outage. |
| 32 outage cycles with alternating SPI arrival order | Both sockets rearmed during every batch. Returning power did not trigger retries until pending removal was acknowledged. One powered pullup write followed final readiness. |
| Stale regulator success with live VBUS and low OUTPUTRDY | One enable remained active for 32 input batches. Stable power completed it. Removal followed by reconnection required one new enable. |

The ARM replay independently checks 64 absent power observations, cooperative retry wakes and 32 pending regulator polls without self waking. Publishing fresh power wakes the waiter. A concurrent removal latch rejects the stale success. Host polls and QEMU assertions do not establish interrupt latency, real SPI slack or progress if the required hardware events never arrive.

### Delayed removal across bus reset and configuration

At `c5084b8` the [host replay](../keyboards/dygma/defy/neuron-wireless/tests/usb/sockets/removal.rs) held a Focus reply and Ctrl+P behind blocked CDC and HID endpoints. VBUS fell and returned before CLOCK_POWER ran. Reopening both endpoints before interrupt delivery let the old writes escape. Resetting and configuring first exposed a second failure. The delayed interrupt cleared the fresh session, including LED state and pending writes.

At `bc4592e` the [USB task](../keyboards/dygma/defy/neuron-wireless/src/lib.rs) checks pending USBREMOVED and the application latch before and after polling the bus. On configuration the [power code](../keyboards/dygma/defy/neuron-wireless/src/power.rs) masks interrupts, services pending flags through the same routine as CLOCK_POWER, clears the application latch and checks live VBUS and pending removal again. The separate pullup latch survives. The next interrupt still processes any new flags.

| Simulated ordering with both sockets active | Result |
| --- | --- |
| Endpoints reopen before interrupt delivery | No stale Focus or key packet. Session offline. |
| Interrupt delivered after reset, before configuration | Fresh version reply, LED value 3 and held keys preserved. |
| Interrupt delivered after fresh writes block | Same result. Both socket orders produced Ctrl, Ctrl+P, Ctrl and release. |
| Second outage during configuration acknowledgement | No initial reports escaped. A subsequent reset and configuration restored the session. |
| Second outage after fresh writes block, before the first interrupt | Fresh writes discarded. Reconfiguration succeeded. |

In the release ELF, CLOCK_POWER and configuration both call `0x2F3D4`. Stores at `0x2F3F2` and `0x2F3FC` precede the removal clear at `0x2F400`. The task reads USBREMOVED at `0x32134` before exchanging the latch. Configuration masks interrupts at `0x32158`, samples USBREGSTATUS and USBREMOVED at `0x32172` and `0x32176`, then restores PRIMASK at `0x32178`.

At `bc4592e` the simulated pending flag increased the largest staggered wait by 48 guest instructions. The staggered table excludes interrupt service and the configuration critical section, which can delay SPIS interrupts. The firmware treats any removal already pending at the configuration callback as old. A single flag cannot distinguish coalesced outages. A new outage after the final check can overlap a write. DMA already submitted remains outside the replay.

### Repeated configuration and interrupt masking

Embassy USB 0.6.0 calls `configured(true)` for each accepted SET_CONFIGURATION(1), even when already configured. The [host replay](../keyboards/dygma/defy/neuron-wireless/tests/usb/sockets/removal.rs) ran 32 bursts of eight requests per condition. At `e669135` one session had no pending power events. The other had removal, detection and regulator readiness before every request with live power restored. All 512 requests succeeded. Both sockets rearmed with alternating arrival order. Each burst produced one set of release reports followed by successful Focus and Ctrl+P checks. Each session enabled USB and connected the pullup once.

The [ARM replay](../keyboards/dygma/defy/neuron-wireless/examples/spis-replay/configuration.rs) compares the previous global mask with the [new CLOCK_POWER mask](../keyboards/dygma/defy/neuron-wireless/src/power/mask.rs). It pends two completion interrupts in sequence inside the first configuration callback. Both handlers set flags consumed by the real bridge on its next poll. The pending case also pends CLOCK_POWER on every callback and publishes synthetic power through SoftwareVbusDetect. The trace checks one POWER delivery per pending request and none otherwise. The model uses priority 6 for all three lines. QEMU did not deliver SPI2 vector 35 on this machine, so IRQ 6 (GPIOTE) represents the second socket alongside IRQ 4 (TWISPI1). Production bindings are unchanged.

At `7ed01c5` each pair gives socket 1 then socket 2 in guest instructions from the injection marker. Entry is the first handler instruction. Rearm is entry into the next mock exchange after a two byte status response. The total includes injection and mock overhead. The numbers exclude physical USB spacing, DMA, real SPIS handlers, executor wake scheduling and peripheral access latency.

| Mask | Pending power | Requests | Handler entry | Rearm |
| --- | --- | ---: | ---: | ---: |
| Global | No | 1 | 37 / 44 | 3436 / 3793 |
| Global | No | 8 | 39 / 46 | 3438 / 3795 |
| Global | No | 32 | 39 / 46 | 3438 / 3795 |
| Global | Yes | 1 | 125 / 132 | 3524 / 3881 |
| Global | Yes | 8 | 126 / 133 | 3525 / 3882 |
| Global | Yes | 32 | 126 / 133 | 3525 / 3882 |
| CLOCK_POWER | No | 1 | 10 / 19 | 3435 / 3792 |
| CLOCK_POWER | No | 8 | 11 / 21 | 3437 / 3794 |
| CLOCK_POWER | No | 32 | 11 / 21 | 3437 / 3794 |
| CLOCK_POWER | Yes | 1 | 11 / 21 | 3522 / 3879 |
| CLOCK_POWER | Yes | 8 | 11 / 21 | 3522 / 3879 |
| CLOCK_POWER | Yes | 32 | 11 / 21 | 3522 / 3879 |

At `e669135` the release ELF reads NVIC enable state at `0x32162`, disables IRQ 0 at `0x32164`, executes DSB and ISB, then calls the shared service at `0x32170`. It samples live status and pending removal before conditionally restoring IRQ 0 at `0x32192`. The wrapper preserves a disabled line and never clears NVIC pending state. This assumes the existing single owner and S140 disabled. Embassy wakers can still enter short critical sections.

Before yielding, the narrower mask allowed earlier handler entry. Both rearm waits grew slightly for eight and 32 requests. The joined USB future consumed the entire immediately ready burst before returning to the bridge. At eight requests even one cycle per guest instruction would exceed the conditional 8,358 cycle interval. Physical hosts must complete control stages between requests. This synthetic stress case establishes neither a missed transaction nor a safe hardware bound.

### Yielding between control requests

At `5fd1299` the [EP0 adapter](../keyboards/dygma/defy/neuron-wireless/src/ep0.rs) started yielding once before fetching the next SETUP. Embassy USB 0.6.0 polls the bus first, awaits the entire control handler, then selects again. The adapter leaves the first SETUP immediate and consumes its yield flag before awaiting. A reset can win that selection without discarding a captured request. Successful, rejected and interrupted handlers all return through the same boundary. Packet splitting, status handling and address changes still belong to the driver. Completion here means the handler returned. On the nRF an OUT status stage may still be on the wire.

[Manual host polls](../keyboards/dygma/defy/neuron-wireless/tests/usb/sockets/bursts.rs) checked 32 configurations and 32 complete report descriptors with HID blocked. Both sockets processed status polls on every turn. Each turn produced one complete control reply and scheduled the next poll. An idle poll stopped waking itself. Reset during the yield discarded blocked input and allowed a fresh address, configuration and descriptor. The 512 request host replay now sees a neutral keyboard report per intermediate configuration on a clean bus. With a removal between requests only the final release set survives.

| Workload | Before yielding at `e669135` | Final at `7ed01c5` |
| --- | ---: | ---: |
| Eight configurations, clean, socket 2 | 22,603 | 3,794 |
| Eight configurations, pending power, socket 2 | 23,283 | 3,879 |
| 32 configurations, pending power, socket 2 | 89,859 | 3,879 |
| Eight descriptor reads, larger staggered wait across socket orders | 5,600 | 2,355 |

These are guest instructions to rearm. Configuration uses the CLOCK_POWER mask. The final build also includes wake handling and the startup retry. At `5fd1299` alone the eight request pending case took 3,882 instructions. The replay continues through all remaining requests after rearming. A single request can still wait indefinitely on hardware.

## Repeat the instruction count

Use the project Rust shell with LLVM objcopy and QEMU available. This run used LLVM 21.1.8 and QEMU 11.1.2. No production dependency was added. The example uses the firmware link layout, so copy its vector table to the emulator's reset address. Only run this example in the emulator. It requests a system reset on termination. The success marker distinguishes completion from panic.

```sh
set -e
cargo build --locked --release --target thumbv7em-none-eabihf \
  -p dygma-neuron-wireless --features device --example spis-replay
elf=target/thumbv7em-none-eabihf/release/examples/spis-replay
mkdir -p target/half
llvm-objcopy -O binary --only-section=.vector_table "$elf" target/half/vectors.bin
timeout 20s qemu-system-arm -machine mps2-an386 -kernel "$elf" \
  -nographic -monitor none -serial none -nic none -no-reboot \
  -device loader,file=target/half/vectors.bin,addr=0,force-raw=on \
  -accel tcg,one-insn-per-tb=on -d exec,nochain -D target/half/arm.log
awk '
/^Trace / {
  i++
  if ($NF == last) next
  last = $NF
  if ($NF ~ /13configuration6inject$/) {cfg=i; a=b=irq1=irq2=power=firstpower=0}
  if (cfg && $NF=="TWISPI1") irq1=i-cfg
  if (cfg && $NF=="GPIOTE") irq2=i-cfg
  if (cfg && $NF=="CLOCK_POWER") {if (!power) firstpower=i-cfg; power++}
  if (cfg && $NF ~ /spis_replay5armed$/) {
    if (!a) a=i-cfg
    else if (!b) b=i-cfg
    else exit 1
  }
  if ($NF ~ /13configuration8complete$/) {
    if (!cfg || !irq1 || !irq2 || !a || !b) exit 1
    count=cases%3==0 ? 1 : (cases%3==1 ? 8 : 32)
    if (power!=(cases%6>=3 ? count : 0) || irq1>=irq2 || irq2>=a) exit 1
    if (power && (cases<6 ? firstpower>=irq1 : firstpower<=irq2)) exit 1
    print "config", ++cases, irq1, irq2, a, b, power
    cfg=0
  }
  if ($NF ~ /spis_replay5begin$/) {start=i; arms=checks=gap=0}
  if (start && $NF ~ /spis_replay5armed$/) arm[++arms]=i-start
  if (start && $NF ~ /spis_replay4idle$/) {
    p=checks%2
    if (checks>=2 && i-seen[p]>gap) gap=i-seen[p]
    seen[p]=i
    checks++
  }
  if (start && $NF ~ /spis_replay6finish$/) {
    if (arms!=2 || checks<2 || checks%2) exit 1
    print arm[1], arm[2], i-start, gap, checks/2
    start=0
    rows++
  }
  if ($NF ~ /10contention7arrival$/) {if (arrival) exit 1; arrival=i}
  if ($NF ~ /10contention7rearmed$/) {
    if (!arrival) exit 1
    print "late", ++late, i-arrival
    arrival=0
  }
  if ($NF ~ /spis_replay7success$/) ok=1
}
END {if (!ok || rows!=5 || cases!=12 || cfg || late!=76 || arrival) exit 1}' target/half/arm.log
```

The first five rows follow the coincident table. The next 12 rows follow the configuration table with a final POWER interrupt count. The 76 late rows use the staggered table order. Each group lists the scan checks, then the last five USB columns. The one bit groups have nine rows each and the full half groups have 29. The parser relies on unstripped marker symbols and one guest instruction per trace block. Recheck markers after compiler or QEMU changes.

## Focus input processing

On 18 December 2026, role and pointer handling added work to the matrix scan. The scan now checks both sockets every eight held or released positions. Four alternating 40 key presses and releases add 20 checks to the five slot boundaries. The contention replay injects an arrival at each of those 25 points plus four USB contention cases per socket. The sparse cases still have five boundaries and four USB cases per socket.

At `d8e89b0` two runs produced identical counts for five paired cases, 12 configuration cases and 76 staggered cases. The largest staggered rearm wait was 5,429 guest instructions. Eight configurations with pending power reached 4,052 instructions for socket two. The dense paired case took 118,595 instructions with a maximum check gap of 5,726. Earlier tables describe their named revisions. These replays use default settings and short CDC commands. The [Focus table replay](focus-timing.md) measures long reads, writes and populated combo loading separately. At `7b5b7f7` both runs of the original 93 cases matched. The largest staggered wait was 5,433 instructions and eight configurations with pending power reached 4,072 for socket two. The dense paired case took 118,452 instructions with a maximum check gap of 5,729. The shared USB mock now supports table transfers, so these differences include instrumentation changes.

## Staggered case 48

In [contention.rs](../keyboards/dygma/defy/neuron-wireless/examples/spis-replay/contention.rs), case 48 has socket two deliver 40 key presses. Socket one finishes just after its first poll. Its next chance to rearm comes after dispatch and the first eight positions. Case 10 swaps the sockets. Neither case has competing USB commands, descriptors or blocked endpoints. The default combo table is empty.

| Cumulative change | Case 10 | Case 48 |
| --- | ---: | ---: |
| Before resolved idle events, `c116ae4` | 4,755 | 5,768 |
| Resolved idle events, `ace192f` | 5,104 | 6,117 |
| Skip empty combo processing | 4,852 | 5,865 |
| Compare and replace matrix rows in one pass | 4,685 | 5,690 |
| Skip special action dispatch for ordinary held keys and include the Superkey fix, `0763603` | 4,358 | 5,363 |

The [combo shortcut](../crates/keyboard-engine/src/combos.rs) still records the matrix so enabling a combo cannot capture already held keys. It waits for keys owned by a disabled combo to be released. The [row comparison](../keyboards/dygma/defy/neuron-wireless/src/lib.rs) preserves fresh presses for remote wake and explicit rescans on unchanged input. [Ordinary key presses](../crates/keyboard-engine/src/keyboard.rs) retain idle, role and HID processing. The eight position service interval is unchanged.

Two final runs matched across all 93 rows using the [instruction count procedure](#repeat-the-instruction-count). Compared with `ace192f`, 52 of 76 staggered waits decreased and 24 increased by at most 16 instructions. The peak remained case 48. These are guest instruction counts for the whole interval. Compiler layout can affect the differences between builds. Physical timing remains unknown.

The separate fast Focus run passed all 178 cases. Poll counts, first IN turns and packet counts matched `ace192f`. This used `one-insn-per-tb=off` for functional checks only.

At `60ce574` the [Superkey interruption changes](lighting-stock.md#interrupted-superkeys-and-overlapping-modifiers) include a shortcut for ordinary keys below Left Ctrl when the role queue is empty. Two runs matched across 93 rows. The case 48 peak fell from 5,363 to 5,100 guest instructions and case 10 fell from 4,358 to 4,095. Across the 76 staggered cases, 32 improved and 44 increased by up to 116 instructions. All 178 fast Focus cases retained their poll counts, first IN turns and packet counts. The SPI workload measures general scan overhead without active Superkey interruption.

The [paired Superkey changes](lighting-stock.md#multiple-pending-superkeys-and-paired-input) at `8b362d0` raised the case 48 wait to 5,331 instructions. At `effc5fc` an empty timeline skips the pending entry search. This reduced 24 staggered waits without increasing any relative to `8b362d0`. Two runs matched across all 93 rows. Compared with `60ce574`, case 48 rose from 5,100 to 5,268 instructions and case 10 rose from 4,095 to 4,259. Of the 76 staggered cases, six improved, two stayed equal and 68 increased by up to 188 instructions. These measure general dispatch and scanning overhead. The paired Superkey USB tests verify ordering without measuring instruction counts during active interruptions. The fast Focus replay retained poll counts, first IN turns and packet counts across 178 cases relative to `60ce574`.

At `69cf5ce` the [mixed burst changes](lighting-stock.md#mixed-bursts-duplicate-bindings-and-saturation) increased the case 48 peak from 5,268 to 5,438 guest instructions and case 10 from 4,259 to 4,433. Both runs matched across all 93 rows. Relative to `effc5fc`, eight staggered waits improved and 68 increased by up to 175 instructions in case 22. All 178 fast Focus cases retained poll counts, first IN turns and packet counts. This regression affects the existing general scan replay. Measuring active mixed interruptions and saturation needs a separate workload.

## Mixed Superkey interruptions

At `c2c8a08` two [ARM replays](../keyboards/dygma/defy/neuron-wireless/examples/spis-replay/superkeys.rs) matched across 30 cases. The map is loaded through simulated Focus before measuring. With a P Superkey and Shift held, both halves send a single slot together. The left half releases Shift and presses R while the right half presses Q. Changing the two left positions changes which event reaches the timeline first. Each socket then completes a two byte confirmation poll. The test repeats with the halves swapped.

All values in the next two tables count **guest instructions**. Data rearm runs from the paired data marker to entry into each socket's next mock exchange. Socket one took 690 and socket two took 1,368 to 1,371. Confirmation rearm starts at the shared arrival marker just before the second mock returns pending. Each row gives the maximum wait for each socket across both assignments. The swap changed waits by at most three instructions.

| Confirmation arrival | Letters first, sockets 1 / 2 | Shift release first, sockets 1 / 2 |
| --- | ---: | ---: |
| After arming both confirmations | 1,449 / 1,855 | 1,449 / 1,855 |
| Between dispatching the two slots | 4,020 / 4,426 | 2,803 / 3,209 |
| Between paired reporting passes | 2,872 / 3,278 | 2,230 / 2,636 |
| After each of the first four rebuild rows | No rebuild | 417 / 823 |
| After the last rebuild row | No rebuild | 2,995 / 3,401 |
| After the second reporting pass | 679 / 1,085 | 679 / 1,085 |
| Before yielding to USB | 1,456 / 1,862 | 1,684 / 2,090 |

The largest wait was case 2. The first reporting pass runs before the next socket check. When Shift is released first, Q interrupts P and rebuilding the held usages adds five socket checks. The last rebuild check leaves the remainder of the pass to run before rearming. Only the final arrival in each order crosses the first HID write. The first two writes are then separated by another 1,129 guest instructions for both orders.

| HID interval at the mock endpoint | Letters first | Shift release first |
| --- | ---: | ---: |
| Paired data to first write | 9,975 to 11,090 | 11,274 to 12,389 |
| First to second write when both rearm before USB | 1,154 | 1,382 |
| First to second write when USB goes first | 2,283 | 2,511 |
| Second to third write | 8,494 | 4,640 |
| Final triggering tick to third write | 4,917 | 4,317 |

The [trace checker](../tools/neuron-inspect/examples/superkey-trace.rs) requires two rearm pairs, three keyboard writes, two tick markers, the expected ordering and final guest success. Each guest case checks the full keyboard reports after measurement. Letters first needs two ticks for the third report. Shift release first needs one. The guest calls ticks directly without sleeping. Counts include the synthetic transport, recording report snapshots and marker overhead. They exclude physical interrupt delivery, DMA, real executor scheduling and host polling. These scenarios use a different workload from staggered case 48 and cannot establish a hardware safety margin.

### HID host polling

The [host test](../keyboards/dygma/defy/neuron-wireless/tests/usb/sockets/lighting_wired/superkeys.rs) at `cdb36c7` models the [advertised 1 ms interval](defy-2.6.0.md#embassy-usb-comparison) with one packet of capacity on IN 0x83. Each of 16 sessions runs 150 simulated frames, varying socket assignments, prior dispatch priority, event order and zero or three missed initial reads. Both halves remain active. All physical keys are released at frame 2.

| Order | Reports on consecutive reads | First through last frame | With three missed reads |
| --- | --- | --- | --- |
| Letters first | Shift+R, Shift+R+Q, R+Q, R, empty | 0 to 4 | 3 to 7 |
| Shift release first | Empty, P, P+Q+R, P+R, P, empty | 0 to 5 | 3 to 8 |

Letters first leaves P pending. In both polling schedules its tap arrives at frame 147 and the empty report at 148, consistent with the strict 144 ms timeout after frame 2. Shift release first already interrupted P. No further tap follows. Every expected report arrived on its first available frame. The 1 ms spacing is imposed by the simulated host. No stock USB capture establishes physical parity.

### Repeat the mixed interruption replay

Run in the development shell. Keep the environment switch local to this example. The trace file can use about 1 GB.

```bash
set -eu
DEFY_MIXED_SUPERKEYS=1 cargo build --locked --release --target thumbv7em-none-eabihf -p dygma-neuron-wireless --features device --example spis-replay
cargo build --locked --release -p neuron-inspect --example superkey-trace
elf=target/thumbv7em-none-eabihf/release/examples/spis-replay
mkdir -p target/interrupt
objcopy -I elf32-little -O binary --only-section=.vector_table "$elf" target/interrupt/vectors.bin
for run in 1 2; do
  timeout 60s qemu-system-arm -machine mps2-an386 -kernel "$elf" \
    -nographic -monitor none -serial none -nic none -no-reboot \
    -device loader,file=target/interrupt/vectors.bin,addr=0,force-raw=on \
    -accel tcg,one-insn-per-tb=on -d exec,nochain -D target/interrupt/arm.log
  target/release/examples/superkey-trace <target/interrupt/arm.log >target/interrupt/run$run.txt
done
cmp target/interrupt/run{1,2}.txt
cat target/interrupt/run1.txt
cargo test --locked -p neuron-inspect --example superkey-trace
cargo test --locked -p dygma-neuron-wireless --test usb mixed_interruptions
```

### Qukey backlog and overflow replay

After the [queue changes](lighting-stock.md#qukey-backlog-and-superkey-overflow) at `01bf48d`, both 30 case runs matched. Relative to `c2c8a08`, the letters first confirmation peak on socket two rose from 4,426 to 4,523 guest instructions in case 2. Socket one reached 4,114. With the Shift release first, the last rebuild row remained the slowest point at 3,007 and 3,416. The first two HID writes were separated by 1,156 or 2,290 instructions for letters first and 1,384 or 2,518 for release first. The larger gaps include the socket turn. The third report still arrived after two ticks and one tick respectively.

Two runs of the general 93 cases also matched. Relative to `c2c8a08`, 48 staggered waits improved and 28 increased by at most 15 instructions. Case 48 fell from 5,438 to 5,418 and case 10 from 4,433 to 4,410. Poll counts, first IN turns and packet counts were unchanged in all 178 fast Focus cases. These workloads check for regressions. The new overflow and dual use tests use simulated USB with both sockets and do not measure instruction counts at saturation.

At `b1d16eb` the prior interval change left all 93 general rows identical to `01bf48d` in two runs. All 178 fast Focus cases retained poll counts, first IN turns and packet counts. The two mixed runs matched across 30 cases. Letters first reached 4,154 and 4,563 guest instructions between dispatches. Shift release first reached 3,006 and 3,415 after the last rebuild row. The first two HID writes retained their spacing. The second to third gaps were 8,306 and 4,695 respectively. The final peak was 137 instructions above the original mixed replay at `c2c8a08`.

### Live remapping replay

At `5bc2dc3` the [remapping changes](bazecor-focus.md#live-remapping) raised the case 48 peak to 5,555 guest instructions and the mixed confirmation peak to 4,595. At `49b57cc` a direct base layer lookup avoids the transparency search when no higher layer is active. Both general runs matched across 93 cases and both mixed runs matched across 30. Relative to `b1d16eb`, case 48 fell from 5,418 to 5,331 and case 10 fell from 4,410 to 4,326. Of 76 staggered waits, 56 improved and 20 increased by at most five instructions.

The mixed confirmation peak fell from 4,563 to 4,543 on socket two. Socket one reached 4,137. When Shift released first the peak moved to the interval between slot dispatches at 3,003 and 3,409. The first two writes were separated by 1,157 or 2,286 instructions for letters first and 1,385 or 2,514 for release first. The next gaps were 8,294 and 4,675. The 178 fast Focus cases retained poll counts, first IN turns and packet counts in both builds. These workloads measure general overhead. The separate emulated USB remapping tests check report content and deadlines during edits.

### Numeric Qukey replay

At `eb10a5c` both runs matched across 93 general cases and both runs matched across 30 mixed cases. Relative to `49b57cc`, 68 staggered waits increased and eight stayed unchanged. The largest increase was 84 guest instructions in case 14. Case 10 rose from 4,326 to 4,353 and case 48 from 5,331 to 5,358. The mixed confirmation peaks rose to 4,191 and 4,597 on sockets one and two. All 178 fast Focus cases retained their poll counts, first IN turns and packet counts.

These replays measure general overhead. The separate [table burst test](../keyboards/dygma/defy/neuron-wireless/tests/usb/sockets/tables.rs) checks that both sockets rearm during the 79 additional yields between acknowledgement and readback for a keymap with its last role at index 634. A full 800 position replacement takes up to 100 slices. The [collision tests](bazecor-focus.md#numeric-qukey-collisions) check readback and HID content. Worst case lookup timing with 70 populated aliases remains unmeasured.

### Modifier mask replay

At `5be4ffb` the two general runs matched across 93 cases and both mixed runs matched across 30. Relative to `eb10a5c`, 52 staggered waits increased, 20 were unchanged and four improved. Case 14 had the largest increase at 175 guest instructions. Case 10 rose from 4,353 to 4,513 and case 48 from 5,358 to 5,518. Checking for matrix changes only with an active dual role and collecting flags inside the usage handler reduced the initial case 48 result from 5,608 to 5,518. The mixed confirmation peaks reached 4,235 and 4,641 on sockets one and two.

All 178 Focus cases retained poll counts, first IN turns and packet counts. The binding replay also checks the extra release and press of usage 102 on turns 11 and 12 when both halves press the same usage. The [flagged tap sessions](bazecor-focus.md#overlapping-flagged-taps) check HID content separately. These timings measure general overhead in QEMU. Hardware slack remains unknown.

### Injected tap replay

At `9fa9804` both general runs matched across 93 cases and both mixed runs matched across 30. Relative to `5be4ffb`, eight staggered waits improved, two stayed unchanged and 66 increased. The largest increase was 40 guest instructions in case 15. Case 10 fell from 4,513 to 4,507 and case 48 fell from 5,518 to 5,515. Mixed confirmation peaks rose from 4,235 and 4,641 to 4,261 and 4,670 on sockets one and two.

All 178 Focus cases retained poll counts, first IN turns and packet counts. These workloads measure general overhead. The [injected tap tests](bazecor-focus.md#injected-taps) verify report order separately. They do not measure hardware timing or spacing between reports.

### Macro keyboard replay

At `b579418` both general runs matched across 93 cases and both mixed runs matched across 30. Relative to `9fa9804`, 46 staggered waits improved and 30 increased. Case 10 had the largest increase from 4,507 to 4,569 guest instructions. Case 48 rose from 5,515 to 5,574. Mixed confirmation peaks rose from 4,261 and 4,670 to 4,283 and 4,689 on sockets one and two.

All 178 Focus cases retained poll counts, first IN turns and packet counts. The [macro keyboard report tests](bazecor-focus.md#macro-keyboard-reports) check usage and modifier ordering separately. These replays measure general overhead. They do not establish physical timing margins or a bound on every explicit macro chord.

### Mixed macro replay

At `8aae6cc` both general runs matched across 93 cases and both mixed runs matched across 30. All 76 staggered waits increased relative to `b579418`, by at most 13 guest instructions in case 21. Case 10 rose from 4,569 to 4,577 and case 48 from 5,574 to 5,585. Mixed confirmation peaks rose from 4,283 and 4,689 to 4,286 and 4,695 on sockets one and two. All 178 Focus cases retained poll counts, first IN turns and packet counts. The [mixed macro tests](bazecor-focus.md#mixed-macro-reports) check report order separately.

### Macro backpressure replay

At `8e55683` both 93 case runs matched `8aae6cc`. Both mixed runs agreed across 30 cases. Neither socket's confirmation counts changed. The second to third HID report gap shortened by six guest instructions in 20 cases and 13 in ten. The 178 Focus scenarios retained poll counts, first IN turns and packet counts. These runs measure ordinary playback overhead. The [blocked endpoint tests](bazecor-focus.md#macro-backpressure) exercise pausing and resuming separately.

### Nested macro replay

At `39b9d53` the new playback and OneShot handling raised case 48 from 5,585 to 5,851 guest instructions. Skipping inactive OneShot handlers at `dfaff38` reduced this to 5,639 and case 10 from 4,846 to 4,634. Compared with `8e55683`, 20 staggered waits shortened and 56 grew. The largest increase was 356 instructions in case 59. Mixed confirmation peaks on sockets one and two changed from 4,286 and 4,695 to 4,314 and 4,720 via intermediate peaks of 4,384 and 4,790.

Each build reproduced its counts across two runs of 93 general and 30 mixed cases. All 178 Focus cases retained poll counts, first IN turns and packet counts. This measures the cost on existing workloads. The [nested macro and OneShot tests](bazecor-focus.md#nested-macros-and-oneshot) check behaviour separately. Deep call timing on the Neuron remains unmeasured.

### Injected layer replay

At `a803fdc` both 93 case runs matched and both 30 case mixed runs matched. Compared with `dfaff38`, eight staggered waits shortened, 24 stayed unchanged and 44 grew. The largest increase was 133 guest instructions in case 15. Case 10 rose from 4,634 to 4,662 and case 48 from 5,639 to 5,667. Mixed confirmation peaks rose from 4,314 and 4,720 to 4,375 and 4,781 on sockets one and two.

All 178 Focus scenarios retained poll counts, first IN turns and packet counts. These are the existing workloads. The [layer tests](bazecor-focus.md#injected-layer-actions) check injected edges and stalled delivery separately. No hardware timing margin has been measured.

### Macro overlay replay

At `770d7db` the 93 general and 30 mixed scenarios each reproduced their counts in two runs. Relative to `a803fdc`, 24 staggered waits shortened, four stayed unchanged and 48 grew. The largest increase was 35 guest instructions in case 22. Case 10 rose from 4,662 to 4,696 and case 48 from 5,667 to 5,701. Mixed confirmation peaks went from 4,375 and 4,781 to 4,473 and 4,879 on the two sockets. Before handling early Qukey flushes, `be83c75` reached 5,672 in case 48 and 4,381 and 4,787 in the mixed runs.

All 178 Focus cases retained poll counts, first IN turns and packet counts. The existing replays characterise the cost on those workloads. The [overlay tests](lighting-hid.md#overlay-gestures-during-macro-playback) exercise waiting child macros and stalled delivery separately. Physical timing remains unmeasured.

## Replaying the second trial

Run the [offline clock and socket commands](startup.md#rtc1-and-internal-rc-after-the-second-trial). The diagnostics suite includes 449 earlier cases and 176 new variants across eleven groups. These runs vary scheduling and inputs. They do not represent independent hardware measurements.

The [observed traffic replay](../keyboards/dygma/defy/neuron-wireless/examples/rearm/registration/observed.rs) starts both ports with CPU semaphore ownership, as indicated by arm 1. It injects 33 two byte transactions on socket 1 and 32 zero byte END events on socket 2, using both orders for tied arrivals. Unlike the previous missing SCK control, socket 2 receives real guest interrupts. Only first and latest lengths were measured. The intervening lengths, repeated FF FF polls and missing write requests are hypotheses. The guest interpolates timestamps between the [hardware samples](physical-recovery.md#second-wired-rust-trial), writes counter ticks to the redirected RTC1, and reads time through Embassy. The recorded timestamps are inputs, not predictions.

Both IRQ paths rearm. Zero length completions produce SPI error status 0x81 before slot parsing, so both invalid DMA and rejected slot counts can remain zero. Neither side binds. The replay matches arm, counts, lengths, zero error counters, absent IDs, reset levels and last completion timestamps of 946 and 931 ms. This explains why zero slot errors cannot establish a working bus.

| Control | Result |
| --- | --- |
| Identical short and empty traffic at one second intervals | Neither half bound at divider 1, at divider 46 or after explicit RC selection with the same input loss |
| Valid frames and 99 ms reply gap | Both halves registered with the original input only reset policy, including after RC selection with an artificial divider of 46 |
| 48 seconds after the recorded traffic with regular housekeeping | Both sockets expired once at normal speed and at one forty sixth speed |
| Same gap with frozen time or one sixty fourth speed | Both expiry counters remained zero |
| Same gap with normal time and no housekeeping polls | Both stayed zero until the first resumed poll, then incremented once |

The artificial divider of 46 uses PRESCALER 45 and advances about 87 ms per four one second polls. The hardware showed 86 ms between completion counts 16 and 20. The poll intervals and USB sampling phase are unknown. Even that divider advances over one second during 48 seconds. The lack of expiry needs another explanation if housekeeping kept running. Pin sharing in [the pin map](spis.md#pins-and-line-settings) remains a hypothesis for missing traffic. QEMU does not model electrical pin ownership.

### Live clock and transfer diagnostics

Run `cargo xtask rearm --registration --spi-diagnostics` offline. All 626 cases passed. The [observed traffic replay](../keyboards/dygma/defy/neuron-wireless/examples/rearm/registration/observed.rs) checks 33 two byte completions on socket 1 and 32 empty completions on socket 2. It distinguishes an advancing counter with no housekeeping from forced housekeeping polls against a frozen counter. Production uses the RTC for scheduling, so both may stop together. A stationary pair alone cannot identify the cause.

Case 2497 exercises every length bucket on both sockets, including overflow. It reads [format 2](neuron-flash.md#reading-the-snapshot) twice through the Focus packet formatter without a housekeeping poll between reads. The scripted active source changes from RC to crystal while the requested source remains crystal. RTC1 moves from 0xFFFFF0 to 48 with PRESCALER 45. The flasher decodes the captured responses in a mock serial link, reporting 64 ticks across wrap and zero completed passes. The next poll updates both the pass count and last tick. The test skips the reader's two second wait. Neither the synthetic interval nor the injected transfer lengths measure hardware timing.

The [handoff trace](startup.md#rtc1-ownership-at-handoff) found a timer restart inside the N2 software interrupt. The [first alarm replay](startup.md#first-embassy-alarm-with-inherited-rtc1-state) found no initial delay from inherited compare state. SPI wakes sustained housekeeping during missing timer interrupts while RTC1 advanced. Keep reset pins as inputs.
