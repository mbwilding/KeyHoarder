# Defy Wireless reboot request

**Experimental. Disabled in the default build.** This is a software entry path for a running Rust application. A failed application may have no working USB stack. Verify [physical recovery](physical-recovery.md) separately. The [live CRC comparison](physical-recovery.md#live-crc-identification) supports historical N2 at `0x77000`. It did not check the parameter pointer, UICR or the final page. The [stock software reboot](physical-recovery.md#stock-software-entry-over-usb) succeeded once. The [first live Rust reboot request](physical-recovery.md#first-wired-rust-trial) failed to enumerate N2. Do not rely on this route.

## Focus extension

The fourth wired trial uses host confirmation only. New `first-save` builds include `key-confirm`, which requires a physical press before the host can request entry. The key alone does nothing special. Keep the internal button accessible if the application, USB or left half fails.

The [Rust flasher entry mode](neuron-flash.md#software-bootloader-entry) checks availability and watches the USB transition. Use its offline preview during development.

`bootloader.reboot` queries availability. It returns `unavailable` in the default build and on an unrecognised device. After the startup checks below, plain `n2-reboot` returns `ready`. The keyed build returns `key-required`.

1. The flasher sends `bootloader.reboot arm` once. The registered left half must have its top left key released. The reply is `waiting`.
2. The [key handler](../crates/keyboard-settings/src/boot_key.rs) consumes a new press at physical row zero, column zero before mapping, regardless of socket. The device clock must have advanced since arming. The press stays hidden from HID through release.
3. The host polls `bootloader.reboot` for `confirmed`. Both press and final command must arrive within the original 30 seconds. The device uses RTC1 and the host independently limits polling. A USB transition, CDC restart, left disconnect or socket change cancels the window. Confirmation is single use.

Only the exact line `bootloader.reboot confirm` with LF or CRLF requests a reset. **Confirmation can erase and rewrite the final flash page.** This Rust extension is separate from the Bazecor update sequence. The key checks physical input and provides no host authentication.

After a complete command, the [CDC task](https://github.com/mbwilding/KeyHoarder/blob/0bbc045/crates/usb-composite/src/cdc.rs) submits the Focus reply and waits 100 ms. A failed reply stops the request. Reset, suspend, deconfiguration and detected USB power loss cancel the session, including a queued delay. A new session clears the partial line and request. The response confirms parsing only. USB delivery, entry into update mode and rollback still require hardware verification.

## Opt-in checks

The [board integration](../firmware/dygma/defy/neuron-wireless/src/neuron.rs) passes Embassy NVMC to the [N2 guard](../firmware/dygma/defy/neuron-wireless/src/n2.rs) only in an ARM build with `n2-reboot`. The ordinary `cargo neuron` build excludes this code. Keep S140 disabled.

* Require the watchdog to be stopped and 512 KiB flash with 4096 byte erase pages and four byte writes.
* Require a bootloader at `0x77000` and MBR parameter page at `0x7E000`. Check both MBR words at `0xFF8` and `0xFFC`, falling back to the corresponding UICR words at `0x10001014` and `0x10001018` when erased. Reject conflicts and missing values.
* Match SHA256 of all 28,500 bytes at `0x77000..0x7DF54` against the [reviewed historical N2 image](n2-bootloader.md#provenance). The lower candidate at `0x75000` remains unsupported.
* Require the page at `0x7F000` to be blank or contain exactly the idle 16 byte record with an erased remainder. Check the page again before writing. Reject existing requests, corrupt records and foreign data.
* Before committing, check USB power and regulator readiness, pending removal, power warning and USB reset flags, and watchdog state again. If the page is blank skip the erase. Otherwise erase only `0x7F000..0x80000`. Write the request, verify its contents and the erased tail, and request a Cortex M system reset only after successful verification. Failure at this step disables the command until restart.

The pinned [record implementation](https://github.com/Dygmalab/Kaleidoscope-Dygma/blob/9b1fc45010916327337cd3275094ed904bab3cbd/src/kaleidoscope/device/dygma/keyboardManager/universalModules/bootloader_util.cpp#L38-L239) uses four little endian words containing version 1, size 16, CRC32 and the request flag. The [CRC routine](https://github.com/Dygmalab/NeuronWirelessLibs/blob/10edd2a74eda112bb76fdafa1a11aa5d4a3a0136/NRf_platform/middleware/utils/dl_crc32.c) uses the reflected IEEE polynomial, starts with all bits set and complements the result. Zero the CRC word for calculation. The idle CRC is `0x4ECB3738` and the requested CRC is `0xF677505D`.

The Rust code omits the [stock EEPROM erase](recovery.md#software-entry-can-erase-settings). The bootloader itself may still write flash. A power interruption during erase or programming may leave a damaged record. The power checks cannot guarantee continuity. The checks identify the reviewed code bytes only and cannot establish board wiring, flash protection or recovery behaviour.

## Offline validation

```sh
cargo test --locked -p dygma-neuron-wireless --lib bootloader
cargo clippy --locked -p dygma-neuron-wireless --features device,n2-reboot --target thumbv7em-none-eabihf -- -D warnings
cargo neuron --features dygma-neuron-wireless/n2-reboot
cargo inspect-neuron --elf target/thumbv7em-none-eabihf/release/dygma-defy-neuron-wireless
cargo neuron
```

The last command restores the default build artifact. All commands above run without a keyboard. Synthetic flash tests cover conflicting pointers, unknown code, CRC values, stale requests, unexpected page contents, erase bounds and readback failure. On 18 December 2026 an additional in-memory check with the extracted historical release accepted the exact code for both populated MBR and erased MBR with matching UICR. This exercised Rust record generation in simulated storage only.

## Key confirmation in QEMU

```sh
cargo xtask alarm --entry legacy
cargo xtask alarm --entry key
```

The [ARM guest](../qemu/alarm/entry.rs) exercises the Embassy timer, both wired sockets, mock USB, CDC parser and N2 guard. The harness redirects peripheral registers to RAM and records the final system reset call. All 24 cases passed on 19 December 2026.

| After acknowledgement | Time to reset call at 32,768 Hz |
| --- | --- |
| Normal RTC1 interrupts, either protocol | 3,277 ticks, about 100 ms |
| RTC1 interrupt withheld, SPI every 33 or 100 ticks | 3,300 ticks |
| RTC1 interrupt withheld, SPI every 1,024 ticks | 4,096 ticks |
| RTC1 interrupt withheld and no SPI wake | No request within 4,096 ticks |
| Frozen counter with both sockets active | No housekeeping or request in 4,096 simulated steps |

A stopped counter reproduces the first trial symptom. The original failure remains unproven. A USB reset cancelled entry while waiting, after the press and one tick before the scheduled write. Cases also covered swapped sockets, held and unrelated keys, disconnect, timeout, power, USB reset flags and watchdog checks.

Successful runs matched all 4,096 request page bytes from the historical replay. Only the idle record case requested an erase at `0x7f000`. Every case preserved both settings pages. The [separate historical replay](#software-entry-in-qemu) accepted the same record without a button. RAM models cannot verify physical erase timing, reset or USB enumeration.

## Software entry in QEMU

The [guest](../qemu/trial-guest/src/bin/startup/button/software.rs) calls the pinned 2.6.0 application’s Focus handler at `0x41614`. It models side responses, keys, timers, HID, logging, flash operations and reset. The test uses the upper layout supported by the live CRC comparison. It sends no USB traffic to hardware.

* The handler rejected `upgrade.neuron` before activation. With two simulated valid halves, live left traffic and a nonzero version, it still rejected the command immediately after `upgrade.start`.
* The key hook at `0x414B8` ignored a different position, an injected press, release and held state. A physical press at row zero, column zero armed the timer. With a one tick threshold, `0x414F4` left the request blocked after one tick and enabled it after two across a 16 bit wrap. This tests the keyboard position independently of the host Escape shortcut.
* With neither half responding, the start handler enabled the same path without a key press. Never rely on the key as the only confirmation.
* On both accepted paths, `0x41726` called the EEPROM erase routine before USB detach. The address calculation at `0x3F446` used the MBR word minus `0x2000`. The call at `0x3F6AE` requested two pages at `0x75000`. The model completed that request. All 8,192 configuration bytes were erased.
* The stock code then detached USB and prepared the request via `0x4350C` and `0x43554`. It requested a final page erase and four word write, waited a nominal 100 ms and requested SoftDevice shutdown. The guest returns at the reset call at `0x41742`.

The [host test](../firmware/dygma/defy/neuron-wireless/src/n2.rs) probes the pinned loader bytes using matching simulated MBR and UICR values and an idle final page. It captures the entire page written by the guarded Rust request. All 4,096 bytes matched the stock result. The guest separately supplies that page to the historical MBR and N2 with the button released. Both stock paths and the Rust page selected update mode, consumed the request and selected normal startup on the next simulated boot. The Rust path preserved all 8,192 configuration bytes. Only the request page needs changing in this model.

These tests join the implementations at the flash page boundary. They do not exercise actual CDC delivery through reset, flash completion on hardware or USB reattachment. If the running firmware cannot serve Focus or rejects its guard, physical access may still be necessary. Do not use software entry on stock merely to inspect the loader.

## Offline candidate with software reboot

```sh
DYGMA_BACKUP=/private/path/export.json cargo xtask trial --historical --candidate --rc-trial --n2-reboot
```

The current command also enables [internal RC and SPI diagnostics](neuron-flash.md#third-wired-trial-with-internal-rc). Ordinary builds remain unchanged. The retired first trial application measured 96,096 bytes with CRC32 `6e0fb349` and SHA256 `42e8a2241d1202610dfccbc1b85d185cb017fb065fb74efc89a8fe9a0a74d8f5`. The erase plan covers 24 pages at `0x2E000..0x46000`. Static RAM leaves 53,852 bytes below the initial stack pointer. The 216 clock cases end at or before the first USB power check, before the N2 probe. The probe is tested separately on the host.
