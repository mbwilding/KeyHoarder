# Wireless Neuron startup audit

This is an offline review of the [pinned Defy 2.6.0 sources and release comparison](defy-2.6.0.md) and the Rust dependencies in Cargo.lock. No on-device startup trace or flash readback exists. Address ranges below exclude the upper bound.

## Entry path

The release starts at `0x27000`. Its RF prefix matches JayLabs `983721e:bin/rf_host_device.hex`. The corresponding README places the MBR at zero, S140 at `0x1000`, the RF host at `0x27000` and the application at `0x2E000`. The tagged application targets S140 7.2.0. The release cannot establish the installed MBR, SoftDevice or bootloader versions.

The local SDK 17.1.0 example in `components/libraries/bootloader/nrf_bootloader_app_start.c` clears and disables external IRQs, configures MBR forwarding and starts the image at `MBR_SIZE`. In `nrf_bootloader_app_start_final.c` lines 80 to 91, it clears CONTROL, PRIMASK, BASEPRI and FAULTMASK before loading that image's MSP and branching. This describes a possible path through S140. The actual bootloader and register state on entry to Rust remain unknown.

### Stack handoff

Decoding the little endian Thumb instructions in the pinned RF image gives the following sequence.

1. The first two words are `0x20009400` and `0x287F5`. At `0x287F4` the RF reset code copies initial data from `0x2CC44` into `0x20005978..0x20005A08`, calls `0x28468` and enters `0x27258`.
2. At `0x27258` it loads the literal `0x20009400` from `0x272B8` and sets SP at `0x27260`. At `0x272A2` it calls `0x28590`.
3. At `0x28590` the bytes `08 B5 4F F4 38 33 5B 68 98 47 FE E7` push r3 and LR, load the handler from `[0x2E004]`, call it via BLX and loop if it returns. This skips the application stack word at `0x2E000`. With the RF stack restored before the call, the application enters with SP at `0x200093F8`, inside RF RAM.

The [application](../firmware/dygma/defy/neuron-wireless/Cargo.toml) enables `cortex-m-rt` 0.7.7 feature `set-sp`. Check the linked Reset handler starts with a load of `_stack_start` (`0x20020000`) followed by `msr msp, r0` before stack use. The runtime initialises .data, .bss and hard float access. Confirm the load image stays in `0x2E000..0x6B000` and all application RAM accesses stay in `0x20009400..0x20020000`. The [linker bounds](../firmware/dygma/defy/neuron-wireless/memory.x) are provisional.

The final RF call does not unmask interrupts. Neither does the Rust Reset sequence. A masked entry could stall USB indefinitely. Verify privileged Thread mode, MSP selection, interrupt masks, pending interrupts and watchdog state before relying on this path. Avoid unconditional interrupt enabling during initialisation.

## Interrupt routing

Each RF external vector is at `0x27000 + 4 × (16 + IRQ)`. The following words include the Thumb bit. The forwarding stubs load a handler from the same offset in the application table and branch to it.

| Peripheral | IRQ | RF vector address | Word | Destination |
| --- | ---: | --- | --- | --- |
| POWER_CLOCK | 0 | 0x27040 | 0x285E7 | [0x2E040] |
| RADIO | 1 | 0x27044 | 0x28779 | RF |
| SPIS1 | 4 | 0x27050 | 0x285FF | [0x2E050] |
| WDT | 16 | 0x27080 | 0x2865F | [0x2E080] |
| RTC1 | 17 | 0x27084 | 0x28669 | [0x2E084] |
| SWI5 / EGU5 | 25 | 0x270A4 | 0x28781 | RF |
| TIMER3 | 26 | 0x270A8 | 0x2877D | RF |
| SPIS2 | 35 | 0x270CC | 0x286F5 | [0x2E0CC] |
| USBD | 39 | 0x270DC | 0x2871D | [0x2E0DC] |

Keep `set-vtor` disabled. Pointing VTOR or the SoftDevice forwarding address directly at Rust could bypass the RF handlers. Check the effective route from the installed MBR and S140 through these stubs, including both SPIS handlers, RTC1, USBD and CLOCK_POWER in the linked application.

## Clock, power and pin configuration

* Arduino `56f19f0:cores/nRF5/main.cpp` and `wiring.c` initialise clocks, power and timers before setup. The tagged configuration uses LF RC. TinyUSB `492de6f` requests the external HF oscillator in `src/portable/nordic/nrf5x/dcd_nrf5x.c`. Its Arduino nRF port selects USBD priority 2. The SDK configuration selects CLOCK_POWER priority 6.
* [Rust startup](../firmware/dygma/defy/neuron-wireless/src/main.rs) requests the external HF crystal and keeps LF RC. Check both clocks and any inherited watchdog on cold and warm entry.
* Tagged `build/Makefile` lines 138 to 139 enable GPIO use of NFC pins and leave pin reset configuration commented out. Nordic `modules/nrfx/mdk/system_nrf52.c` can program NFCPINS. Tagged `src/mainDefy.cpp` sets REGOUT0 to 3.3 V and resets if a change is required. [P0.09 and P0.10 LED use](../IMPROVEMENTS.md#neuron-status-led) is confirmed in the released image. Confirm P0.18 button routing, P0.15 boot input and P0.28 and P0.29 side resets before driving pins.
* In `embassy-nrf/src/lib.rs`, `uicr_write_masked` skips equal values and rejects changes requiring a zero bit to become one. With `reset-pin-as-gpio` enabled and `nfc-pins-as-gpio` absent, the requested PSELRESET words and NFCPINS bit are all ones. These paths cannot program a cleared bit. Debug is `NotConfigured` and REGOUT0 has no override. Existing routing and supply settings therefore matter. Recheck the resolved feature set after dependency changes. Do not erase or rewrite UICR to reconcile a mismatch.
* After Embassy initialisation, the Defy Wireless application reads UICR NFCPINS. If GPIO is enabled, PWM1 drives green on P0.10 and red on P0.09 at up to 20 of 2,500 ticks at 125 kHz, the stock green level. The [status](../firmware/dygma/defy/neuron-wireless/src/led.rs) is orange without a Bluetooth host, red when a half on its battery reads 20% or less and green otherwise. The owner saw orange in the Bluetooth menu and green after connecting on 26 December 2026. The low battery red has not been seen. It skips the LED entirely in NFC mode. This is independent of keyboard brightness and idle timers. The LED routine never writes UICR.
* Stock 2.6.0 clears NFCPINS bit 0 itself at `0x2E6A6..0x2E6F0` and resets, so a unit that has run it keeps P0.10 as GPIO until UICR is erased. The startup replays return `0xffffffff` for NFCPINS, so they skip the LED.
* The status LED is active high in stock. `0x443DC` and `0x440F8` call `static_green` at `0x40CA8` with brightness 2 of 255. It stores compare 2,480 with the polarity bit clear, which holds the pin low for 2,480 ticks and high for 20. The red channel gets 2,500 and stays low. The driver sets the idle level low at `0x3CDD8`. Active low would light red fully. `0x440AC` stops the LED while keyboard lighting is disabled. No other color is requested and no caller depends on USB, RF or Bluetooth. Rust drove the pin constantly low until 26 December 2026, which is off. This is a binary trace. The corrected level has not run on hardware.

### Watchdog and clock handoff

Keep the Rust watchdog untouched for the [historical N2 startup path](n2-bootloader.md#startup-and-recovery) with a stopped watchdog. The [QEMU trace](#watchdog-trace-in-qemu) found no start request. A running watchdog at application entry would require a separate plan for the enabled channels. The installed loader and watchdog state remain unknown.

The tagged build disables the application watchdog by default. `Defy_v2.6.0:src/mainDefy.cpp` lines 400 to 401 call the wrapper. Both initialisation and feeding in `10edd2a:Watchdog_timer/Watchdog_timer.cpp` lines 42 to 68 require `NRFX_WDT_ENABLED`. The application `src/sdk_config.h` lines 2134 to 2153 set this to zero and define an inactive 2,000 ms reload value. The local SDK 17.1.0 `integration/nrfx/legacy/apply_old_config.h` overrides the flag only when `WDT_ENABLED` is defined. The tagged build files, pinned Arduino build definitions and application configuration supply no such override or `USE_APP_CONFIG`.

In the released HEX, the WDT vector at `0x2E080` points to a loop at `0x4C96E`. The two literal references to WDT base `0x40010000` at `0x3B9A8` and `0x3BA50` lead to RUNSTATUS reads at `0x3B98C` and `0x3BA32`. This matches the LF clock checks in the local SDK `integration/nrfx/legacy/nrf_drv_clock.c` lines 129 and 197. A running watchdog can keep LFCLK active. A scan of the 178,008 decoded release bytes found no little endian reload literal `0x6E524635`. Code can construct a value without a literal. The release omits the installed bootloader.

Embassy nRF 0.11.0 waits in `src/lib.rs` lines 1161 to 1258 for HFCLKSTARTED and LFCLKSTARTED without a timeout before housekeeping can run. The wired prototype leaves the watchdog untouched. Before a trial establish RUNSTATUS, enabled reload channels (RREN), their owners, timeout (CRV), sleep behaviour and LF clock state at handoff. If running, verify the remaining time through clock startup and the longest executor stall. The requested 1 ms housekeeping delay does not bound service latency. Feeding unknown channels could hide a failed owner.

### Clock trace in QEMU

The [clock guest](../qemu/trial-guest/src/bin/startup/clocks.rs) extends the [watchdog replay](#watchdog-trace-in-qemu) through the linked Rust `main`, Embassy executor and `embassy_nrf::init`. The first USBREGSTATUS read in the application marks success. Run the [extended rehearsal](neuron-flash.md#offline-trial-rehearsal) with `--historical`.

**The handoff leaves a running LF clock in the model.** Historical N2 writes LFCLKSRC 1 (crystal) at `0x78950`. With RUNSTATUS clear it clears LFCLKSTARTED and requests LFCLKSTART at `0x7BAC8`. With the watchdog running it skips that start. Both paths wait for LFCLKSTAT bit 16 at `0x7B978`. They accept the running flag with either source in the tested inputs. No HF crystal start or LF stop was observed in these N2 paths. S140 and RF made no observed changes to the monitored clock tasks, events or source before Rust entry.

Embassy clears HFCLKSTARTED, requests HFCLKSTART and waits for a fresh event. It then writes LFCLKSRC 0 (internal RC), clears LFCLKSTARTED, requests LFCLKSTART and waits for another fresh event. There is no intervening LFCLKSTOP or check of the active source. RTC1 initialisation clears and starts the counter, then waits for zero. These are polling loops before USB setup or housekeeping. An Embassy timer scheduled by the application cannot time out these waits.

| Input for each of nine boot paths | Observed result | Cases |
| --- | --- | ---: |
| Immediate responses | Reached USB power setup | 9 |
| Delays of 32 N2 status reads, 64 HF reads, 128 LF reads and 16 RTC reads | Reached USB power setup | 9 |
| Inherited HF running and stale HF event, then fresh events | Reached USB power setup | 9 |
| No previous LF event, then fresh events | Reached USB power setup | 9 |
| LFCLKSTAT never running | N2 waited before handoff | 9 |
| HF event absent, with or without a stale event and running HF clock | Embassy waited before selecting LF RC | 18 |
| Running LF clock and stale event, no fresh LF event | Embassy waited before RTC1 setup | 9 |
| RTC1 counter remained nonzero | Embassy waited before USB power setup | 9 |

All 81 replays matched. Each of the 45 stalled cases required 4,096 consecutive reads at the same instruction. This is a guest observation limit. The firmware has no corresponding timeout. A process timeout fails the test. In the tested release build the Embassy waits were at `0x2F99C`, `0x2F9B2` and `0x2F9E0`. The guest checks register order and repeated instruction addresses dynamically so relocation is allowed.

The Cortex M MPU traps selected accesses to redirected N2 registers and the application peripheral ranges. A guest exception handler supplies scripted read values and checks stores. The clock cases leave the application instructions intact. The guest supplies synthetic trim data, erased UICR inputs and the existing watchdog and USB scenarios. It reports LF crystal running on the normal N2 start path and LF RC running on the inherited watchdog path. The interrupt and oscillator behaviour of an nRF52833 is outside this model.

**Before a hardware trial**, establish whether a repeated start generates a fresh event for each inherited clock state, which LF source remains active and whether RTC1 advances after clear. A zero counter alone cannot establish that it is ticking. The trace does not establish that silicon accepts the LF source change while running. Do not assume a forced LF stop is safe with an inherited watchdog. The local SDK `integration/nrfx/legacy/nrf_drv_clock.c` documents watchdog ownership of LFCLK.

### Bounded clock startup in QEMU

**Experimental and offline only.** Run the [extended rehearsal](neuron-flash.md#offline-trial-rehearsal) with `--historical --bounded-clocks`. The [build script](../tools/xtask/src/trial.rs) verifies the two source file hashes, copies the cached Embassy nRF 0.11.0 crate and workspace into a temporary directory and patches only those copies. The ordinary firmware and its lockfile stay unchanged. Use `--historical --candidate` to run the [native trial candidate](neuron-flash.md#native-trial-candidate) through the whole rehearsal. The application parks in a WFE loop on failure. Only the QEMU harness changes the checked four bytes of this loop in guest memory to report the reason. The saved ELF has no dependency on the test observer.

An application preflight alone cannot bound the original HAL. Selecting the internal HF option skips its HF request, but the pinned HAL always configures and starts LFCLK. The RTC1 driver also waits indefinitely for a zero counter. The experiment replaces the HAL clock section with a status check and changes the RTC1 wait inside the temporary driver. All other application startup code runs through the first USB power read on success.

The [preflight](../tools/xtask/patches/embassy-nrf-clock/trial_clock.rs) runs before `embassy_nrf::init`.

1. Read WDT RUNSTATUS first. If running, stop the experiment before any application clock or HAL setup. Neither channel ownership nor remaining time is established. The application never starts or feeds a watchdog.
2. Mask only the HF and LF start interrupts before sharing CLOCK_POWER with USB. Accept a running LF crystal or RC source. Reject other running sources. When stopped, wait for a pending start, or select RC and request a start if none is pending. Never stop or reconfigure an active LF clock.
3. Require HFCLKSTAT to report a running crystal. Wait for an existing request or issue one start. An internal HF oscillator cannot satisfy this check. Ignore stale or absent STARTED events.
4. Recheck both clocks before HAL initialisation, inside the HAL and after the RTC checks. Require a zero counter after RTC1 clear and start, then a nonzero counter before enabling its IRQ. This catches a timer frozen at zero.

Each wait permits 256 volatile reads with 255 core delay intervals. The LF, HF and individual RTC waits request 128,000, 6,400 and 64 cycles per interval respectively. At 64 MHz these requests total 510 ms, 25.5 ms and 255 µs per wait. Pacing works without RTC1 or a crystal event. Loop overhead, interrupts and the actual oscillator frequency affect elapsed time. These are uncalibrated budgets. The [guest](../qemu/trial-guest/src/bin/startup/bounded/model.rs) supplies the last successful response on read 256 for each wait and separately defers each response to read 257 to check the cutoff. The MPU handler advances the stacked Thumb IT state when emulating conditional stores. Without that step a trapped conditional store could incorrectly change execution of the following timeout loop.

The [matrix](../tools/xtask/src/trial.rs) crosses 24 inputs with all nine historical boot paths. Cases that simulate clock loss or different sources at Rust entry are injected faults. They do not imply those transitions occurred in the original trace.

| Outcome | Cases |
| --- | ---: |
| Reached the USB power read, including active and pending clocks, stale events and final poll readiness | 36 |
| LF or HF readiness timed out | 12 |
| RTC1 failed to clear or advance within the budget | 12 |
| Unsupported LF source or loss of an established clock | 9 |
| Running watchdog detected before application clock changes | 138 |
| Missing LF running flag stalled historical N2 before application entry | 9 |

For the original nine clock inputs with a stopped watchdog, 21 of 27 cases reached USB setup, including all nine cases lacking a fresh HF or LF event. The other six split evenly between an RTC clear timeout and a stall inside N2. The application cannot recover a wait that precedes its reset vector.

The failure loop provides no USB diagnostics or automatic reboot. An inherited watchdog can still reset the device. Without a reset, leaving the loop requires external intervention. Verify physical recovery with a failed application, actual timing margins and watchdog ownership before relying on this approach. The experiment does not model oscillator settling, asynchronous stop requests, watchdog expiry, later clock drift or USB enumeration. A single observed counter transition only establishes progress during the check.

### Watchdog trace in QEMU

Run the [extended rehearsal](neuron-flash.md#offline-trial-rehearsal) with `--historical`. The [watchdog guest](../qemu/trial-guest/src/bin/startup/button/watchdog.rs) starts at the MBR reset handler and runs historical N2, S140 7.2.0, the stock RF host and the Rust Reset handler up to the first instruction of `main`. It uses the historical upper pointer, populated MBR words, an idle request record and synthetic peripheral inputs. Each case starts in a fresh emulator.

| N2 path | Initial RUNSTATUS and RREN pairs | RR0 observations per case |
| --- | --- | --- |
| Normal boot without USB power | (0, 0), (1, 1), (1, 4) | 3 |
| Normal boot with USB power and regulator ready | Same three | 3 |
| Button entry, release, wait in update mode and simulated CDC `S#` | Same three | 23 |

All nine paths reached Rust with the following observations.

* At `0x7B5C0` and `0x7B5C8`, N2 requested CONFIG 0 and CRV `0x10000`. This corresponds to pausing during sleep and debug halt and a nominal two seconds at 32,768 Hz. The store at `0x7B5D4` targets NVIC ISER0 through the literal at `0x7B88C`. It enables interrupt 16. At `0x7B5FE` N2 added channel zero to the supplied RREN mask.
* The RUNSTATUS read at `0x78958` affected LF clock setup. A stopped input reached LFCLKSTART at `0x7BAC8`. A running input took the already active path via `0x78960`. The guest supplied LFCLKSTAT ready in both cases.
* N2 wrote `0x6E524635` to RR0 at `0x7BBA4` even with RUNSTATUS clear. The guest checked and cleared the RAM capture at each idle wait and at S140 entry. All 87 samples matched. Channels 1 through 7 remained untouched, including channel 2 with initial mask 4.
* Neither S140 nor RF nor Rust Reset produced a further observed reload. The guest sampled again at RF entry and Rust main entry. The S140 and RF probes restored their original reset vectors and stack pointers before continuing.

Two read-only MPU regions cover the original TASKS_START address `0x40010000` and its redirected RAM address `0x210000`. Separate deliberate guest stores faulted at the expected addresses. No boot path triggered either guard. RUNSTATUS is an input, so its unchanged value alone would prove nothing about a start request.

The RAM model records attempted configuration writes. It does not enforce configuration locks, count watchdog ticks, expire, simulate reset retention or establish whether an inherited watchdog accepts a reload. The guest advances the RTC at idle waits and supplies CDC input directly. USB signalling, interrupts during the wait and Embassy clock startup are outside this test. An inherited watchdog on another channel could expire even while N2 writes RR0. Keep installed RUNSTATUS, ownership and available startup time open for hardware acceptance.

## RF and BLE ownership

The RF README prohibits initialising the gateway after enabling S140 and prohibits enabling S140 after gateway initialisation. Switching from the gateway to BLE requires a chip reset. Passing through S140 at boot does not establish that the SoftDevice is enabled.

* The RF header places the API table at `0x27200`. The tagged `rf_host_device_api.c` supplies clock, PPI and millisecond callbacks. `RF_manager/Radio_manager.cpp` initialises and enables the gateway and opens pipes. Reserve RADIO, TIMER3 and SWI5. Validate the callback ABI and lifetime before calling the table.
* BLE `01ea9aba:Ble_composite_dev.c` lines 154 to 164 request SoftDevice enablement and configure BLE RAM. Confirm the required RAM start does not exceed the RF allocation base `0x20005978`.
* The SDK S140 headers `nrf_nvic.h` and `nrf_soc.h` reserve priorities 0, 1 and 4, several peripherals including POWER_CLOCK, RADIO, RTC0 and TIMER0, PPI channels 17 through 31 and groups 4 and 5. The current USB prototype assumes S140 is disabled. Before enabling it, replace unrestricted PRIMASK critical sections with SoftDevice compatible exclusion and review NVIC ownership. The [POWER handler](../firmware/dygma/defy/neuron-wireless/src/power.rs) drives `SoftwareVbusDetect` directly and [housekeeping](../firmware/dygma/defy/neuron-wireless/src/main.rs) reads VBUS. Before enabling S140, replace both direct accesses and the CLOCK_POWER binding with SoftDevice power events or shut down USB first.

## Checks before a trial

1. Inspect each linked build for the stack switch, handler addresses, segment bounds and resolved runtime features. Preserve the exact RF prefix for any candidate combined image.
2. Establish the installed boot path, storage boundaries, settings backup and a tested recovery route on a spare unit. The pinned TinyUSB nRF port has a commented out DFU hook. Do not assume a serial reset will recover a failed application.
3. Only with explicit approval and available debug access, observe the stock reset and application entry state on cold and warm boots. Record masks, VTOR, MSP, pending IRQs, clocks, watchdog, power and UICR configuration. Stop if access is protected. Keep identifiers and private settings out of Git.

## RF vector replay

The [interrupt guest](../qemu/connection-guest/src/interrupts.rs) uses QEMU MPS2 AN511 because the usual AN386 exposes only 32 IRQs. AN511 runs a Cortex M3 and supports both SPI2 at IRQ 35 and USBD at IRQ 39. The guest uses the integer instruction subset shared with the M4. It loads the first 28 KiB of the hash checked release, sets VTOR to 0x27000, supplies five application vector entries and replaces only the terminal RF handlers at 0x2AF08, 0x2BA5C and 0x28A98 with recorders. Each recorder checks IPSR against its own expected IRQ.

The test pends all eight lines with PRIMASK set. CLOCK_POWER, SPIS1, RTC1 and SPIS2 use P6, USBD uses P2 and the three RF lines sweep P0 through P7 independently. All 512 assignments crossed with eight BASEPRI thresholds delivered 32,768 interrupts in 4,096 bursts. Each burst stayed quiet while masked, delivered exactly the eligible subset when PRIMASK cleared and drained the remainder when BASEPRI cleared. Priority ties resolved by IRQ number.

This demonstrates vector routing under the chosen VTOR and priorities. Actual gateway priorities, the installed boot chain, the behaviour of the final handlers and timing on nRF hardware remain unverified. Run the two guests with [run.sh](../tools/xtask/src/connection.rs).

## Repeated interrupts inside a handler

The [vector guest](../qemu/connection-guest/src/interrupts.rs) also exercises each ordered pair of the eight lines, with all eight priorities on each distinct line and a single shared priority for the same line. The first handler sets the second line pending twice with barriers between requests. Each case runs with interrupts open and with PRIMASK held across both requests.

Of 7,296 cases, only the 1,568 unmasked cases with a higher priority incoming IRQ delivered both requests. The other 5,728 coalesced to one delivery. The test also verified which calls nested before the first handler returned, including the same line being pended again. Any gateway integration needs to drain retained events or buffers and cannot infer packet counts from NVIC entries. These software requests do not model peripheral event retention.

## Executing the final RF call

The [offline trial rehearsal](neuron-flash.md#offline-trial-rehearsal) checks the extracted application and combined hashes, then loads the pinned RF prefix and linked application into QEMU on the MPS2 AN386. The [guest](../qemu/trial-guest/src/bin/startup/main.rs) starts at the final RF function at `0x28590` with the RF stack and vector table. It replaces the first instructions at Rust `main` in guest memory with a jump to a register recorder. The RF function, application vectors and Reset handler execute unchanged.

All 32 combinations of two RAM fills, PRIMASK 0 or 1 and BASEPRI `0x00` through `0xE0` in steps of `0x20` reached the recorder. The RF push left its saved r3 at `0x200093F8` and the preceding 24 guard bytes intact. Reset selected MSP `0x20020000`, initialised data, cleared BSS and enabled FPU access. Thread mode remained privileged with RF VTOR and both interrupt masks unchanged.

## Interrupt masks from RF reset

The same script runs the [RF startup model](../qemu/trial-guest/src/bin/startup/rf.rs) from the pinned reset vector at `0x287F4`. Each of the 32 initial states runs with ten register combinations. The first 320 runs retain the original RF calls. Another 320 runs redirect four BL instructions to probes that record PRIMASK and BASEPRI, restore the scratch registers and branch to the original targets with the original return addresses.

| Call site | State sampled | Destination |
| --- | --- | --- |
| `0x28806` | After copying RF data | System initialisation at `0x28468` |
| `0x2880A` | After system initialisation | Runtime entry at `0x27258` |
| `0x2729A` | After clearing RF BSS | Constructors at `0x272F4` |
| `0x272A2` | After constructors | Application handoff at `0x28590` |

All 1,280 samples and all 672 Rust entry records retained the incoming pair. The script checks QEMU translated RF blocks for expected paths and rejects MSR, CPSID, CPSIE or SVC instructions. Separate disposable probes briefly set PRIMASK or BASEPRI and restored it before returning. Each failed its corresponding sample assertion despite the restored final value.

AN386 lacks the nRF register map. In both groups starting at RF reset the guest checks and redirects seven address loads and one literal to RAM. It tests factory word `0x10000130` unequal to 13 and equal to 13 with `0x10000134` set to 0, 1, 2 and 3. Each runs with reset reason bit zero clear and set. Checks cover the 17 trim copies, clock register writes, conditional UICR read and POWER write, reset reason write, RF data, BSS and final return address. The RAM records the value written to RESETREAS without emulating write semantics. The register inputs are synthetic.

These runs stop before Embassy starts and assume privileged Thread mode, RF VTOR and no incoming interrupts. The installed loader, MBR, S140 and physical peripheral effects remain outside the model. With the [tested priorities](#rf-vector-replay), PRIMASK 1 blocks all tested external lines. BASEPRI `0x80` alone allows P2 USBD while blocking P6 CLOCK_POWER, RTC1 and both SPI lines. Verify the upstream handoff before changing interrupt ownership or enabling interrupts.

## Historical N2 through S140

Run the [extended rehearsal](neuron-flash.md#offline-trial-rehearsal) with the cached historical combined image. The [script](../tools/xtask/src/trial.rs) pins both original HEX hashes. The first `0x26634` bytes of the decoded historical image, including zero padding in the HEX gap, match the SDK S140 7.2.0 file. Zero padding provides no evidence of installed MBR pointer values. The guest retains its own first two vector words and loads MBR vectors from offset 8. It uses the historical loader at `0x77000`, the pinned 2.6.0 RF prefix and the candidate Rust application.

The [AN386 guest](../qemu/trial-guest/src/bin/startup/loader.rs) starts after USB teardown, in privileged Thread mode with VTOR zero. Each path uses ten RF input combinations, two RAM fills and eight BASEPRI levels.

* In 320 cases at `0x7C1F2`, PRIMASK was clear and disabled IRQ 0 was either pending or clear. N2 cleared NVIC state and issued SVC 0x18 at `0x775C2`. MBR command 6 stored `0x1000` at `0x20000000`. IRQ 0 was clear on arrival.
* In 320 separate cases at `0x7C21E`, the guest supplied return code 7, r4 set to `0x1000` and both PRIMASK values. This exercises the fallback store without invoking a masked SVC. It does not establish that the supplied MBR would return 7.
* N2 cleared CONTROL, PRIMASK, BASEPRI and FAULTMASK before branching to S140 via `0x1004`. The S140 reset at `0x25FE0` selected the RF stack, then `0x25FD4` stored `0x27000` at `0x20000004` before branching through the RF reset vector. The guest redirects the POWER and ICACHE register addresses to RAM and checks the writes. All four RF samples and Rust entry saw both masks clear in every case. VTOR stayed zero.

The separate [AN511 guest](../qemu/trial-guest/src/bin/routes.rs) seeds the two observed forwarding words and VTOR zero. It runs the original MBR, S140 and RF interrupt routes with the same terminal recorders as the [direct RF replay](#rf-vector-replay). All 32,768 deliveries in 4,096 bursts and 7,296 ordered nested cases matched, including 1,568 double deliveries. The guests are separate because AN386 lacks the higher IRQ lines and AN511 lacks RAM at the N2 code address. Preserve the inherited route in firmware.

This is a replay of the final handoff. It excludes cold MBR startup, earlier N2 initialisation, USB teardown, physical peripheral behaviour, Embassy startup and the installed revision. In particular, do not infer a running or stopped watchdog. The historical WDT literal references include RUNSTATUS reads at `0x78958` and `0x79368`, configuration and channel selection at `0x7B5BE..0x7B602`, refresh paths at `0x78C18`, `0x78C84` and `0x7BBA4`, and timeout event handling at `0x7CA50`. None of those references establishes a TASKS_START write.

## RTC1 and internal RC after the second trial

The [second wired trial](physical-recovery.md#second-wired-rust-trial) recorded a crystal request, RC running at the initial sample, early SPI timestamps advancing slowly and no idle timeouts. **The pinned binaries provide no evidence of an inherited slow RTC1 divider.** The [SPI replay](spis-timing.md#replaying-the-second-trial) also shows that a slow divider alone cannot reproduce the missing bytes.

Reproduce offline in the development shell. Neither command requires a device or private backup.

```sh
cargo xtask rc
cargo xtask rearm --registration --spi-diagnostics
```

### Prescaler evidence

RTC1 is at `0x40011000`. COUNTER is at offset `0x504` and the 12 bit PRESCALER at `0x508`. With a nominal 32,768 Hz source the counter rate is `32,768 / (PRESCALER + 1)` Hz. Embassy nRF 0.11.0 uses 32,768 ticks per second for RTC1. Its driver configures CC3 and interrupts, clears and starts RTC1 and reads COUNTER. It leaves PRESCALER untouched.

* Historical N2 calls `0x78734` from `0x7B666`. Stores at `0x78758` and `0x78760` request RTC1 stop and clear. The store at `0x7B698` writes zero to PRESCALER. The [watchdog guest](../qemu/trial-guest/src/bin/startup/button/watchdog.rs) seeds 45, checks the stop and clear requests and requires zero at idle checks, S140 and RF entry. The [old redirection](../qemu/trial-guest/src/bin/startup/button/flash.rs) replaced only the add at `0x7B690`. The subsequent subtraction sent this access to `0x111508` instead of the shared `0x220508`. Both instructions are now replaced. All nine watchdog handoffs and the original 216 clock cases passed again.
* Stock 2.6.0 independently sets zero. The [registration guest](../qemu/replay-guests/examples/rearm/registration.rs) runs its timer setup at `0x3AEC4`, stubs the queue constructor and follows the call at `0x3AEE8` into the RTC driver. The initialised data mapping resolves the instance at `0x20009A4C` to `0x523F8` in flash. Its first word is RTC1. Redirecting that pointer and seeding 45 confirms the store at `0x3B210` writes zero. This agrees with APP_TIMER_CONFIG_RTC_FREQUENCY in the pinned SDK configuration.
* These are executed stores to RAM registers. They establish the requested values. They cannot establish whether real hardware latched the writes or what the oscillator did afterwards.

### Switching before Embassy initialisation

At `0x7B978..0x7B97E` N2 tests LFCLKSTAT bit 16. It can continue when the clock runs on RC even though LFCLKSRC requests the crystal. The [experimental build](../tools/xtask/src/trial.rs) runs the same [RC selector](../tools/xtask/patches/embassy-nrf-clock/selector.rs) as the registration replay before HAL, RTC1 and SPI setup. Without the explicit RC option the bounded build still adopts the inherited source. Only the [reviewed RC application](neuron-flash.md#third-wired-trial-with-internal-rc) is pinned for a trial.

The experiment refuses a running watchdog and checks for a zero prescaler before changing LFCLK. With simulated exclusive ownership, it preserves matching RC, waits out a pending start, or stops a running mismatched source. It waits for both running and request bits to clear before selecting RC and requesting a fresh start. It verifies STARTED, LFCLKSTAT, LFCLKRUN, LFCLKSRC and LFCLKSRCCOPY. It rechecks RC and the prescaler across HAL setup and after RTC1 clears and advances.

The [register model](../qemu/trial-guest/src/bin/startup/bounded/rc_model.rs) runs 32 inputs through nine historical boot routes. Of 288 cases, 18 reached the first USB power check, 75 stopped on injected conflicts or faults, 186 refused inherited watchdogs and nine stalled in N2 waiting for LFCLK. Successful inputs covered temporary RC with crystal requested, running crystal, matching RC, pending start and last permitted stop and start polls. Faults covered nonzero or changed prescaler, stuck stop, missing fresh event, wrong source copy and clock loss after starting RTC1. These tests end before actual SPI setup. The separate socket guest exercises SPI after selection. They assume clock ownership and simulate hardware transitions. Neither proves safe physical switching while S140 or RF may be using the clock.

### RTC1 ownership at handoff

Run `cargo xtask rc` offline. The RC startup guest delivers N2's pending timer software interrupt and tests taking over RTC1. The normal 216 clock cases still inject elapsed time without servicing that interrupt.

1. Historical N2 queues timer work by setting IRQ 20 pending at `0x78A10`. The [idle hook](../qemu/trial-guest/src/bin/startup/button/watchdog.rs) checks the redirected pending bit and calls the original SWI0 handler from vector `0x77090` at `0x7C2F5` before advancing time. This approximates delivery at an idle boundary. It does not reproduce interrupt preemption or deliver subsequent RTC compare interrupts.
2. The [MPU trace](../qemu/trial-guest/src/bin/startup/clocks.rs) requires STOP and CLEAR from N2, then START at `0x7C482`. The handler enables compare 0 in EVTEN and INTEN and writes CC0 at `0x7C49A`. CC0 was 3277 on the six normal routes and 1638 on the three button routes. All nine reached S140 with both enables set and no intervening STOP. The previous replay omitted this START. The measured sequence establishes which tasks were requested. Counter movement remains synthetic.
3. The MPU covers physical addresses `0x40000000..0x40040000`, the redirected RTC1 and, from S140 entry, the full redirected POWER and CLOCK page. S140 reads `0x40000914` at `0x26004` and writes 0x43 over the seeded 0x40 at `0x2600A`. Neither S140 nor RF changed LFCLK or the RTCs before Rust entry on these paths. This excludes asynchronous clients, other boot paths and the installed loader revision.
4. Embassy nRF 0.11.0 uses CC0 for alarms and CC3 for period tracking. Its RTC1 startup sets interrupt bits and clears and starts the counter. An inherited CC0 event or interrupt enable could influence the first alarm. No test has linked this overlap to the missing SPI data.

The [temporary HAL](../tools/xtask/patches/embassy-nrf-clock/rc_prepare.rs) rejects unexpected RTC1 enables before taking over. It masks CC0 interrupt and event routing, requests STOP, compares two counter reads separated by a delay, clears COMPARE0 and unpends RTC1 in the NVIC. It checks the masks and event again before entering the RC selector. The guest injects a pending NVIC bit and requires it to clear. Cases 36 through 39 inject another enabled channel, continued counting, a stuck interrupt enable and a stuck event. Each fault stops before LFCLKSTOP on all three routes without a watchdog. A stable counter alone cannot prove STOP completed.

### First Embassy alarm with inherited RTC1 state

Run `cargo xtask alarm` in the offline shell. All 42 cases passed, including eight [settings page snapshots](history/focus-storage.md#read-only-settings-page-diagnostic). **The inherited CC0 states tested here did not delay the first timed housekeeping pass.** The first pass ran immediately at counter 1. Embassy replaced the old CC0 value with 34, giving a delay of 33 ticks (about 1.007 ms). Fourteen runs covered clean state, both N2 deadlines, both with a pending event and IRQ, pending IRQ alone and a masked stale event. Each completed another 100 passes exactly 33 ticks apart, beyond both old deadlines. The active variants handled 300 two byte status transfers per socket.

The [script](../tools/xtask/src/alarm.rs) builds an isolated copy of the rearm example with the housekeeping closure and socket setup from `main.rs`. It checks the pinned Embassy nRF 0.11.0 sources and exposes the existing time driver initialiser. The [guest](../qemu/alarm/alarm.rs) uses the real timer queue, executor, RTC1 IRQ at priority 6, SPI handlers and bridge. It runs separately from N2, seeding CC0 with 3277 or 1638 and modelling crystal requested, RC running and zero prescaling throughout. PAC registers are backed by RAM. The guest injects counter ticks, compare events and NVIC pending bits, and checks interrupt enable and clear writes. This omits physical oscillator behaviour, autonomous PPI, RF forwarding, USB and actual interrupt latency.

Cases 0 through 14 run without SPI arrivals. Add 15 for both sockets receiving status polls at offsets 4, 14 and 24 in each 33 tick interval. Delays below are measured in simulated RTC ticks from the initial pass.

| Cases | Input | First timed pass |
| --- | --- | --- |
| 0 to 6 | Clean or inherited state | 33 |
| 7, 8 | Additional compare event at tick 1 or 30 | 33 |
| 9 | Additional compare event at tick 31 | 34 |
| 10 | Additional compare event at tick 32, counter resumes | 33 |
| 11 | Empty pending IRQ after arming | 33 |
| 12 | First compare IRQ delayed to tick 40 | 40 idle, 37 with SPI |
| 13 | All compare IRQs withheld | None idle, 37 with SPI |
| 14 | Counter held at 1 | None even with SPI |

The extra events are stress inputs. An overwritten N2 deadline cannot generate them by itself. At tick 31 the driver programs a compare at least three ticks ahead. At tick 32, one tick before the deadline, its safety check retries inside a critical section. A socket wake can repoll the timer in Thread mode and enter the same retry even with clean CC0. The MPU traps the actual CC0 stores and checks PRIMASK and the interrupted context. Cases 10, 25 and 32 advance the counter after eight writes. All recover. Cases 30, 31 and 33 keep it frozen and stop observation after 64 writes with interrupts still masked. In case 31 both SPI END events and IRQs remain pending with no rearm. These counts are injection limits, not measured hardware durations.

An ongoing masked retry would also block normal USB interrupt service. The [second trial](physical-recovery.md#second-wired-rust-trial) still answered diagnostic queries. A permanent retry therefore fits poorly. A frozen counter outside that window permits SPI handling while timed housekeeping stops. With a moving counter and missing RTC IRQ, SPI can still wake housekeeping, but it stops again when traffic ends.
### USB diagnostics after SPI silence

Cases 34 through 37 join the firmware USB and bridge futures in the same Embassy task. The mock USB driver accepts actual CDC requests and captures the format 2 replies. All four cases inject 33 two byte transfers and 32 empty transfers on the other socket. The burst is compressed into the first 20 ticks. The guest queries before silence and at scripted gaps of two and 48 seconds. It jumps the counter between observations and does not model every intervening timer interrupt.

| RTC1 treatment | Completed housekeeping passes at 2 and 48 seconds | Timeouts per socket |
| --- | --- | --- |
| Deliver compare at tick 34 and at each later observation | 3, 4 | 1 |
| Freeze at tick 20 | 1, 1 | 0 |
| Delay until after the two second query | 2, 3 | 1 |
| Withhold the compare IRQ throughout | 2, 3 | 1 |

With an advancing counter, a USB wake polls the bridge and handles expiry before the query returns. The delayed interrupt also rearmed the alarm 33 ticks ahead. Only the frozen counter reproduced the missing timeouts with working CDC in these four cases. Neither the transfer distribution nor the source of a hardware clock fault follows from this test.

### Internal RC trial guards

The [third trial](neuron-flash.md#third-wired-trial-with-internal-rc) explicitly enables the bounded RC path. The [preflight](../tools/xtask/patches/embassy-nrf-clock/rc_prepare.rs) samples PPI channel enables, radio state, clock calibration interrupt enables and RTC0 and RTC2 counters, interrupt masks and event routing. It checks once before taking over RTC1 and again before selecting RC. Any observed activity prevents the switch. The early watchdog refusal and RTC1 checks remain in place. Reset pins stay inputs. The wired application calls neither the RF gateway nor SoftDevice enable.

The [startup cases](../tools/xtask/src/trial.rs) use the same application bytes as the guarded upload rehearsal. Cases 40 through 48 inject each conflicting register in turn. Cases 49 and 50 introduce PPI or RTC2 activity at the second sample. All stop before LFCLKSTOP. Cases 51 through 56 check missing HF crystal, HF clock loss, RTC clear and progress failures, last permitted polls and missing N2 clock status. The register model supplies idle readings in the success paths. Two quiet samples cannot exclude dormant clients or a change after the last sample. Actual oscillator switching and XL pin availability are unverified. The fault loop has no USB endpoint. Physical recovery is required if it stops there.
