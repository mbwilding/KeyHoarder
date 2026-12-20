# Stock Defy lighting pipeline

## Evidence

Use the [2.6.0 revisions](defy-2.6.0.md#source-revisions) plus the two nested Git objects below. Inspect the objects with `git show`. The checked out lighting library has a different implementation. This trace combines tagged source with constant searches in the published images. It does not establish installed behaviour. No keyboard was accessed.

```sh
lib=official/NeuronWireless_defy/libraries
git -C "$lib" ls-tree 10edd2a NeuronLedLibrary
git -C "$lib/NeuronLedLibrary" ls-tree d81eb70 LedModeSerializable
git -C "$lib/NeuronLedLibrary" show d81eb70:Colormap-Defy.cpp
git -C "$lib/NeuronLedLibrary/LedModeSerializable" show 2ba2c6c:src/LedModeSerializable-Layer.h
git -C "$lib/Communications" show bd2d9b0:src/device/keyScanner/CommunicationsKS.cpp
```

## From Focus to the halves

The [application](https://github.com/Dygmalab/NeuronWireless_defy/blob/Defy_v2.6.0/src/mainDefy.cpp#L344-L380) registers the effects. The [board configuration](https://github.com/Dygmalab/NeuronWireless_defy/blob/Defy_v2.6.0/src/keyboard_config.h) defines 178 positions per layer. Kaleidoscope paths below are relative to `src/kaleidoscope`. Lighting library paths are relative to `NeuronLedLibrary`.

* `LED-Palette-Theme-Defy.cpp:103..176` reads and writes sixteen RGBW entries in that order. Storage complements each byte. The Focus response and the outgoing palette use normal values. A write commits, broadcasts the palette and refreshes the effect.
* `Colormap-Defy.cpp:94..148,199..347` handles ten layers of 178 palette indices. Each layer uses positions 0 to 34 for left keys, 35 to 69 for right keys, 70 to 122 for left underglow, 123 to 175 for right underglow and 176 to 177 for the Neuron allocation. Storage packs the first index in the **high** nibble. A write commits, sends all key layers then all underglow layers to the left, repeats on the right and refreshes the effect. In layer mode a layer change sends `Layer.mostRecent()` and refreshes the last two local positions.
* `plugin/LEDControlDefy.cpp:274..489` and `plugin/FocusSerial.h:32,67` handle `led.at`, `led.setAll` and `led.theme` as RGB triples. The full theme is 534 values. These operate on a legacy colour buffer. In `device/dygma/keyboardManager/KeyboardManager.cpp:395..490`, sync handles brightness and the Neuron flag. The local PWM writes are commented out. There is no matching half buffer upload here. The legacy `LED_MAP` aliases entries 35 to 68 and 69 to 102. Index 176 writes a separate Neuron colour, but the getter uses the array where the final two entries default to zero. Preserve the separate palette and layer routing above.
* `KeyboardManager.cpp:160..183,253..316,792..800` selects `led.brightness` and `led.brightnessUG` only when both reset inputs are high and BLE is not initialised. Otherwise it selects the two `.wireless` values. Defaults are 255 for both wired values and 125 for both wireless values. Setters apply the selected pair and persist settings. Disabling LEDs sends zero brightness. `plugin/IdleLEDsDefy.cpp` and the host power hook in `mainDefy.cpp` also change enablement. `led.fade` updates the stored layer effect flag. Its setter does not directly transmit a new mode.

## Partial edits and legacy aliases

The [Rust Focus parser](../crates/keyboard-settings/src/lib.rs) accepts a prefix beginning at position zero. There is no offset field. With no values the same command reads the whole table. An edit replaces only the supplied groups, subject to the legacy aliases below.

| Command | Smallest edit | Maximum | Delivery |
| --- | --- | --- | --- |
| `palette` | One RGBW colour, four bytes | 16 colours | All three chunks and a mode refresh for each half |
| `colormap.map` | Two indices from 0 to 15 | 890 pairs | Ten key rows, ten underglow rows and a mode refresh for each half |
| `led.theme` | One RGB colour, three bytes | 178 colours | Legacy buffer only |

For example, `palette 255 0 0 0` replaces the first colour and preserves colours 1 through 15. `colormap.map 2 3` replaces the first two positions of layer zero. Neither shortens the SPI packets expected by a stock half. [Bazecor](history/lighting-bazecor.md) normally saves complete layers and the palette.

The pinned loops in `LED-Palette-Theme-Defy.cpp:115..143`, `Colormap-Defy.cpp:109..148` and `LEDControlDefy.cpp:459..489` check for LF before each group. The tagged `FocusSerial.h:67..84` uses Arduino `parseInt`, which can skip line boundaries while searching for a missing field. The Rust port validates the entire line first. Incomplete groups, excess fields and out of range values leave the tables and pending lighting unchanged. An interrupted line is discarded on session reset. This deliberately avoids stream timeouts, truncation and accidental reads from the next command.

The [legacy buffer](https://github.com/mbwilding/keyboard/blob/0bbc045/crates/focus-protocol/src/settings/legacy.rs) exposes 178 logical RGB entries backed by 141 distinct readable colours and a separate Neuron colour. The same mapping applies to `led.at`, `led.setAll` and `led.theme`. Later writes win when two logical indices share a pixel.

| Legacy index | Read and write behaviour |
| --- | --- |
| 0 to 34 | Independent, except for the aliases of zero below |
| 35 to 68 | Each shares a pixel with the index 34 higher |
| 69 to 102 | Same pixels as 35 to 68 |
| 103 to 174 | Independent |
| 175 | Reads black and ignores writes |
| 176 | Writes the local Neuron colour and reads pixel zero |
| 177 | Reads and writes pixel zero |
| 178 to 255 | `led.at` reads black and ignores writes |

These aliases do not apply to the 178 positions in a colour map row. In layer mode the last two row entries select RGBW colours for legacy writes to 176 and 177. Position 177 can therefore change the readback of 0, 176 and 177. The legacy RGB commands omit white. A layer event refreshes these two positions, including repeated moves. A palette, map or mode write clears the legacy buffer before activating the current effect. The Rust port synchronises changes from key events before the next Focus command. It uses row zero outside the ten lighting rows. Legacy writes alone never schedule half uploads.

### Release evidence

`2fa34ea:src/keyboard_config.h:30..56` supplies 176 explicit values for the 178 byte array. `9b1fc45:src/kaleidoscope/device/dygma/keyboardManager/universalModules/Hand.h:39..40` defines 88 LEDs per hand. The [pinned release check](#effect-identity) compares all 178 bytes at Neuron address `0x512FA`, including the final `FF 00 00`. The setter at `0x43CD8` checks the range and handles 176 separately. The getter at `0x43DCC` uses the same table for all valid indices. The layer handler at `0x40608..0x40628` writes 176 then 177. See `LEDControlDefy.cpp:260..271` for clearing the buffer and `LED-Palette-Theme-Defy.cpp:38..48` for the two local writes.

[USB tests](../keyboards/dygma/defy/neuron-wireless/tests/usb/lighting.rs) exercise boundaries, reset and effect changes. The [paired socket tests](../keyboards/dygma/defy/neuron-wireless/tests/usb/sockets/lighting_wired.rs) verify preserved suffixes, complete wire updates and retry isolation. Core tests compare every valid theme prefix against ordered individual writes.

## SPI payloads

`Communications/src/Communications_protocol.h` assigns these commands. `CommunicationsN2.cpp` offers each packet to both sides. A connected wired model accepts its own destination or broadcast 0, then stamps sender 5. Route by logical side, independent of socket order. The [SPI frame](defy-2.6.0.md#half-protocol) carries a complete 32 byte slot. CRC covers the header and declared bytes only.

| Command | Payload or action |
| --- | --- |
| 20 BRIGHTNESS | Key brightness, underglow brightness, effect owner, take control. The ordinary owner is 0 and take is 1. A zero take releases that owner. |
| 21 MODE_LED | Serialised effect described below. |
| 22 LED | The pinned keyscanner callback is empty. |
| 23 PALETTE_COLORS | Starting palette entry 0, 6 or 12 followed by six, six or four RGBW entries. See the size discrepancy below. |
| 24 LAYER_KEYMAP_COLORS | Layer number 0 to 9 and 18 bytes for 35 indices. |
| 25 LAYER_UNDERGLOW_COLORS | Layer number 0 to 9 and 27 bytes for 53 indices. |
| 28 RETRY_LAYERS | Empty request from the half when a mode arrives with incomplete configuration. |

`Colormap-Defy.cpp:163..197` registers CONNECTED actions for the palette, key layers and underglow layers in that order. That is 23 packets per half before brightness, mode and other traffic. RETRY_LAYERS registers key layers, palette, underglow and mode reselection in that order. Other plugins also handle connection events. The exact bus sequence remains unverified. The half checks configuration and known host state before applying a mode in `CommunicationsKS.cpp:211..328,406..411`.

**Packing hazards**

* The ARM bitfields for commands 24 and 25 put the first index in the **low** nibble. For indices 3 and 12 expect storage byte `3C` and SPI byte `C3`. The sender leaves the unused final high nibble uninitialised. Use zero for deterministic synthetic frames.
* Command 23 copies 24, 24 and 16 colour bytes after the offset, but declares only 24, 24 and 16 bytes **including** that offset. The last white byte can still occupy slot padding. The receiver copies `header.size - 1`, leaving white channels 5, 11 and 15 untouched. The release check below corroborates the discrepancy. The Rust sender includes the offset in the declared length.

## Palette discrepancy in the release

The [pinned images](defy-2.6.0.md#repeat-the-release-check) corroborate both sides of the source trace. Palette entries are numbered from zero. A stale white component at entries 5, 11 and 15 is a predicted consequence of this copy path. Physical output has not been observed.

* Neuron application addresses `0x40684..0x4073C` set command `0x17`, insert size 24 in the low seven bits of header byte 2 and copy colours to packet offset 5 after writing start indices 0 and 6 to offset 4. The last chunk inserts size 16 and starts at index 12. The three copy calls are at `0x406B4`, `0x406FA` and `0x4073C`.
* The [published half](stock-half.md#reproduce-the-trace) registers command `0x17` at file offsets `0x11186..0x111A4` and `0x115E4`. The Thumb pointer at `0x11494` is `0x10015335`, corresponding to offset `0x10334` after removing the Thumb bit and subtracting `0x10005000`. The handler masks the size to seven bits, multiplies the starting entry by four, subtracts one from the size at `0x10344` and calls the copy routine at `0x1034A` with source offset 5. The resulting lengths are 23, 23 and 15.
* [Offline Rust tests](../keyboards/dygma/defy/neuron-wireless/tests/usb/lighting.rs) reproduce the missing bytes even when the last white byte is physically present in slot padding. They also project all 40 layer packets for two halves from a synthetic table. Sender ID 5 and zero unused nibbles are explicit test choices. These are reference calculations, separate from runtime transmission.

To repeat the Neuron disassembly with LLVM, verify the original release hash first. The first line is a type 03 start record that LLVM rejects. Omit it only in the temporary disassembly input. Keep every data record. The Rust inspector reads the unmodified file.

```sh
release='official/Firmware-release/Defy/Wireless Neuron/2.6.0/Wireless_neuron.hex'
mkdir -p target/lighting
tail -n +2 "$release" >target/lighting/data.hex
llvm-objcopy -I ihex -O binary target/lighting/data.hex target/lighting/neuron.bin
llvm-objcopy -I binary -O elf32-littlearm -B arm \
  --rename-section .data=.text,alloc,load,readonly,code,contents \
  target/lighting/neuron.bin target/lighting/neuron.elf
llvm-objdump --adjust-vma=0x27000 --triple=thumbv7em-none-eabihf \
  -d --no-show-raw-insn target/lighting/neuron.elf >target/lighting/neuron.dis
```

## Asynchronous wired delivery

The Rust target is the unmodified 2.6.0 half. The [codec](../crates/keyboard-engine/src/lighting.rs) uses the existing commands, CRC, sender 5 and one 32 byte slot per read. Two choices follow the receiver where the stock sender disagrees.

* Palette sizes 25, 25 and 17 cover the offset and every RGBW channel. The last copy ends at byte 64, exclusive.
* The released Stalker reader at half file offset `0xB7C8` uses payload offsets 10, 12, 14 and 16. A 17 byte payload puts the default RGBW values 100, 0, 0 and 100 at those offsets. Rendering remains unverified.

[Focus](../crates/keyboard-settings/src/lib.rs) publishes complete validated edits to one volatile display state. Each [peer](../crates/keyboard-engine/src/delivery.rs) tracks 25 lighting bits and a separate optional sleep request. A poll advertises DATA_READY. Only an accepted read request builds and consumes one pending slot. Edits can replace unsent data while an armed reply stays intact. There is no positive acknowledgement of rendering. Both ports continue to accept keys independently.

1. After connection, prioritise the handshake, host status and any pending keyscan interval. Send three palette chunks, ten key layers, ten underglow layers, brightness and finally mode. Set the more bit while another eligible reply remains. Use the announced hand for the map slice. Discard peer progress on timeout, reboot or disconnect.
2. An empty command 28 starts a fresh transfer for the requesting half with keys before palette. Repeated requests during the retry coalesce. The half issues this request after an incomplete configuration at offsets `0x10554..0x1058A`. Command 21 with a single zero requests a mode refresh at `0x10608..0x10624`. Command 53 requests host status. Both refresh the mode for connected peers when online.
3. A layer change in layer mode schedules the latest mode without resending maps. Layer indices outside the ten lighting rows use row zero. The physical effect key cycles through 0 to 7. Numeric Focus modes cover 0 to 10. Host suspension schedules zero brightness and defers mode until resume. Reset inputs select the brightness pair.

The [socket tests](../keyboards/dygma/defy/neuron-wireless/tests/usb/sockets/lighting_wired.rs) use the Embassy bridge with two simulated masters in both assignments. They check actual transmitted bytes, typing during uploads, invalid writes and requests, mid-transfer edits, timeout with a stale armed slot, retry, resume and momentary changes. Run `direnv exec . cargo test --locked -p dygma-neuron-wireless --test usb lighting`.

The port sends effect snapshots. Periodic animation synchronisation, idle policy, ownership changes, live battery and pairing displays and the Neuron's own LEDs remain incomplete. Mode 10 sends inactive display state with erase clear. No RF or pairing action is involved. Test physical rendering and retry timing only after recovery approval.

## Momentary layer changes

In layer mode, both activation and release reach `Colormap-Defy.cpp:44..55,82..87`. The new top layer is serialised as a mode update. The preloaded colour maps remain on the halves. `LedModeCommunication.h:42..56` gates sending on the host connection. The [Layer Lens notification](history/lighting-hid.md) follows its own plugin hook and travels to the host.

In `LedModeSerializable-Layer.h` the keyscanner deserialiser sets `delay_ms` to 10. The update routine copies the selected palette colours into key and underglow outputs, marks them updated and handles a brightness fade when enabled. With fade disabled it sets the delay to zero. With fade enabled, returning to layer zero resets the fade state and delay. The field alone does not establish when the first frame is rendered. Check the scheduler, link backlog and actual refresh as part of the [later latency investigation](../IMPROVEMENTS.md#immediate-layer-lighting).

## Effect selection

In Kaleidoscope `9b1fc45`, `plugin/LEDControlDefy.cpp:40..100,435..457` checks the first argument byte of `led.mode`. A lowercase `n` or `p` selects the direction. `plugin/FocusSerial.cpp:29..59` drains the suffix. Thus `n` and `next` work, as do `p`, `prev` and `previous`. Any other suffix after that first letter also works. The Rust parser waits for LF to commit the change, so a USB reset discards an unfinished command. A write returns only the terminator. Query `led.mode` for the actual index.

| Starting index | Next | Previous |
| --- | --- | --- |
| 0 | 1 | 8 |
| 1 to 6 | Add one | Subtract one |
| 7 to 10 | 0 | Subtract one |

`plugin/LEDControlDefy.h:23..27` and `key_defs.h:157,164,175` define the physical actions. The enabled path in `LEDControlDefy.cpp:205..249` keeps the last effect press until the modifier state is known. The [Rust keyboard](../crates/keyboard-engine/src/keyboard.rs) resolves next (`0x4300`) and previous (`0x4301`) once per processed scan. Either Shift reverses the direction. Holding the action does not repeat it. Focus ignores Shift. See [LED toggle](#led-toggle) for deferred presses.

The [USB tests](../keyboards/dygma/defy/neuron-wireless/tests/usb/lighting.rs) check fragmented commands, physical actions, modifier reports and legacy colour refresh. The [wired tests](../keyboards/dygma/defy/neuron-wireless/tests/usb/sockets/lighting_wired.rs) check command 21 payloads on both socket assignments, including the active layer and fade on return to mode 0. Effect steps alone leave the palette and colour map queues untouched. These checks do not establish physical rendering or animation synchronisation.

## LED toggle

Kaleidoscope `9b1fc45:src/kaleidoscope/plugin/LEDControlDefy.h:27` defines `Key_LEDToggle` as `0x4302` (Bazecor 17154). In `LEDControlDefy.cpp:191..272` each press toggles once. Disabling clears the legacy colours and stops ordinary effect refresh. The last physical next or previous press remains pending until reporting resumes. Shift is sampled then. Focus can still change the selected mode. The refresh guard covers modes 0 through 7 because the plugin subtracts three from eleven registered modes. Modes 8 through 10 remain eligible for refresh.

In `device/dygma/keyboardManager/KeyboardManager.cpp:160..184,312..316,395..405` a change in enabled state triggers a brightness check. The [wired implementation](../crates/dygma-split-link/src/wired.rs) keeps the configured brightness and sends command 20 with `[0, 0, 0, 1]` while disabled. Focus edits still update readback. Tables remain transferable, and normal mode updates wait until lighting returns. The bridge sends the current brightness and mode without forcing a table upload. Already armed slots remain intact. USB resume and a new half connection enable lighting again, following `src/mainDefy.cpp:275..296` and `plugin/IdleLEDsDefy.cpp:144..156`.

The [USB tests](../keyboards/dygma/defy/neuron-wireless/tests/usb/lighting.rs) cover pending effects, Shift, legacy readback, the mode 7 to 8 boundary and resume. The [socket tests](../keyboards/dygma/defy/neuron-wireless/tests/usb/sockets/lighting_wired.rs) check both assignments, brightness edits while dark and a fresh handshake. These are simulated packet checks. Automatic idle timers, special mode rendering and physical light output remain unverified.

## Automatic idle lighting and side sleep

The [timer state](../crates/keyboard-engine/src/keyboard/idle.rs) follows Kaleidoscope `9b1fc45:src/kaleidoscope/plugin/IdleLEDsDefy.h:34..45` and `IdleLEDsDefy.cpp:53..171,182..262`. The [Bazecor preferences](history/lighting-bazecor.md#lighting-over-usb-serial) use integer seconds. These defaults apply to uninitialised stock settings. The Rust port keeps edits in RAM.

| Focus command | Default | Behaviour |
| --- | ---: | --- |
| `idleleds.time_limit` | 600 | Blank lighting when both reset inputs are high and BLE is inactive. Never issue side sleep in this branch. |
| `idleleds.wireless` | 300 | Blank lighting in the other branch, including a single low reset input. |
| `idleleds.true_sleep` | 0 | Allow a sleep request to connected halves only when enabled and already dark in the second branch. |
| `idleleds.true_sleep_time` | 60 | Additional delay before requesting side sleep. Zero permits sleep on the first later millisecond. |

Both lighting limits accept zero to disable automatic blanking. Writes preserve elapsed time. `Runtime.h:121..125` uses wrapping subtraction and a strict greater than comparison. At 1,000 ms a one second timer is still active. At 1,001 ms it expires. The existing millisecond housekeeping task runs these checks without waiting on SPI or USB. In the USB build the two GPIO inputs select the branch independently of which halves have completed a handshake.

* The stock scanner dispatches holds and releases as well as presses in `device/dygma/keyboardManager/KeyboardManager.cpp:533..578`. Ordinary input restarts both timers and wakes automatic blanking while retaining the first report. It leaves a manual toggle off. The Rust bridge remembers held positions between scans.
* `src/mainDefy.cpp:367..376` registers LED control before the idle plugins. `plugin/LEDControlDefy.cpp:29..32,205..249` consumes LED controls and resets timers on press. A next or previous effect alone does not wake automatic blanking. The pending effect uses the modifier state when lighting returns.
* The sleep clock restarts on activity, wireless blanking and leaving the fully wired state. The delay also applies to manual disable. A fresh registration followed by CONNECTED resets timers and enables the lights. An in-place handshake or duplicate CONNECTED enables them without resetting elapsed time. See Communications `bd2d9b0:src/device/neuron/defyN2/CommunicationsN2.cpp:112..136,170..177` and `common/Communications_side.cpp:197..220,244..253` under the Neuron directory. Rust tracks fresh registrations per port. Stock shares one flag across callbacks.
* `CommunicationsN2.cpp:626..644` broadcasts an empty SLEEP (4) to connected sides. `src/device/keyScanner/CommunicationsKS.cpp:56..64,171..178` turns off LEDs and RF and calls battery management. WAKE_UP (5) is deprecated. Rust queues one request per connected SPI peer, after lighting, without adding sleep to the normal startup or retry sequence. Input cancels unsent requests. An armed slot remains immutable. The tests inject a subsequent key to check the Neuron path. They cannot prove how a sleeping half wakes or whether its first physical key reaches the Neuron.

**USB suspend is separate.** The timer runs while the USB session is online. The [host wake path](spis.md#wired-lifecycle-and-wake) retains its permission checks. Embassy enables lighting on resume. The stock application declares that intent at `src/mainDefy.cpp:275..296`, but the pinned `plugin/HostPowerManagement.cpp:40..88` has AVR and SAMD branches only. Stock nRF callback execution is unconfirmed. The half also has an independent disconnected host timer in `CommunicationsKS.cpp:119..156,331..379` controlled by host status byte 2. No RF transport, BLE transport or physical power transition was tested.

Run `cargo test --locked -p defy-core --lib keyboard::idle` and `cargo test --locked -p dygma-neuron-wireless --test usb lighting_wired`. The [socket replay](../keyboards/dygma/defy/neuron-wireless/tests/usb/sockets/lighting_wired.rs) exercises both assignments with advancing time, repeated SPI polls, Focus settings, command 20, one empty command 4 per peer, cancellation and fresh versus repeated handshakes.

## Idle activity during key processing

In Defy 2.6.0, `src/mainDefy.cpp:354..376` places Combos, OverlayKey, CapsWord, AutoShift, KeyRoleManager and LEDControl before IdleLEDsDefy. DynamicMacros comes later. At Kaleidoscope `9b1fc45`, `plugin/IdleLEDsDefy.cpp:129..139` resets both clocks for every event that reaches it. A physical position can be down without sending an event to this hook.

| Input | When activity reaches idle | Stock evidence under `plugin/` |
| --- | --- | --- |
| Combo | Buffered members stay silent. A match counts while held. The first release ends the action. A remaining member stays silent until its release. An unmatched buffer counts when replayed. | `CombosDygma.cpp:318..345,397..438,476..549,602..760` |
| Qukey, Superkey or AutoShift | A pending decision stays silent. A resolved tap wakes once. Ordinary resolved holds keep the lights on through release. | `Qukeys.cpp:40..153,304..325`, `SuperkeysHandler.cpp:221..319,369..401`, `Superkeys/Actions/ActionsDriver.cpp:103..130`, `AutoshiftDygma.cpp:54..90,164..226` |
| Macro | A physical trigger counts. A Focus trigger alone does not. Injected key presses and releases count even with explicit HID reporting. A sequence also injects its zero terminator. Waits, report instructions and an unchanged virtual key do not refresh the clock. | `DynamicMacros.cpp:33..65,163..282,320..325` |
| Consumed commands | Overlay and CapsWord triggers bypass ordinary activity. LED actions reset on press and retain their own enable rules. An ordinary unbound position can still count. | `OverlayKeyDygma.cpp:91..116,152..153`, `CapsWordDygma.cpp:73..103`, `LEDControlDefy.cpp:205..230` |

The combo idle gate and match window use strict elapsed time checks. Zero disables the idle gate. Stock scans incoming keys before expiring the window in the reporting hook, so a final member arriving in that scan can still complete a match. See `CombosDygma.cpp:249..253,751` and `Runtime.cpp:39..51`.

The [core tests](../crates/keyboard-engine/src/keyboard/idle.rs) check activity separately from HID reports. The [USB test](../keyboards/dygma/defy/neuron-wireless/tests/usb/sockets/lighting_wired.rs) blanks both halves and checks the brightness and mode packets after a Qukey tap, combo match or buffered macro press in both socket assignments.

**Timing limits.** Stock blocks during macro playback while the cycle timestamp stays fixed. Rust deliberately keeps USB, SPI and idle checks running. A long wait can blank the lights before the next injected event wakes them. Nested plugin interactions and physical wake latency remain unverified.

### Superkey release timing

In Kaleidoscope `9b1fc45`, `plugin/SuperkeysHandler.cpp:287..315,395..401` delivers the matrix event before the pending Superkey runs. In `plugin/Superkeys/Superkey/Superkey.cpp:110..125,133..207`, a press sets both clocks. Held scans refresh the tap clock. Release clears the pressed state and leaves the tap clock unchanged. A resolved hold ends on release. Qukey style bindings can finalise immediately when no earlier Superkey is pending.

**Correction to the earlier comparison.** The release handler alone does not show the usual physical path. `plugin/Qukeys.h:211..218` enables an eight event queue. `plugin/Qukeys.cpp:61..79,109..127,178..181,304..325,490..497` restores a queued release as held input before flushing the edge, including the head release when no earlier press for that address remains. This refreshes the Superkey clock and can cross the hold threshold. A nonmodifier release can bypass restoration when the queue already contains a single event at another address. The [Rust scanner](../crates/keyboard-engine/src/roles.rs) models the first changed position as queued for a fresh scan. Multiple accumulated physical edges can differ.

The [USB replay](../keyboards/dygma/defy/neuron-wireless/tests/usb/lighting.rs) sets a 10 ms hold threshold and 20 ms tap timeout. After pressing at 100 ms and holding at 106 ms, release at 110 ms restores the hold at the exact threshold. The tap fires at 131 ms. With the same intervals and release one millisecond later, a single hold pulse fires on release and no delayed tap follows. The [idle test](../crates/keyboard-engine/src/keyboard/idle.rs) checks wake at 1,165 ms after a queued release at 1,020 ms with the default 144 ms timeout. Direct releases, repeat presses and wrapping milliseconds have separate tests.

### Interrupted Superkeys and overlapping modifiers

These are source comparisons with Kaleidoscope `9b1fc45` and offline Rust replays. The paths below start in `src/kaleidoscope/plugin/`. See [Roles](../crates/keyboard-engine/src/roles.rs), [keyboard reports](../crates/keyboard-engine/src/keyboard.rs) and [USB tests](../keyboards/dygma/defy/neuron-wireless/tests/usb/lighting.rs).

`KeyRoleManager.cpp:604..610,680..686` gives Qukeys the first opportunity to queue a physical event. `SuperkeysHandler.cpp:145..213,225..287,322..401` records modifier edges, skips injected events and captures modifiers when enabling a Superkey. Repeated taps keep that initial snapshot.

| Sequence | Expected behaviour from the pinned source |
| --- | --- |
| Shift down, Superkey down, Shift up, Superkey up | A delayed A tap sends Shift, Shift with A, Shift, then an empty keyboard report. |
| Superkey down, Shift down, Shift up, Superkey up | Shift was absent at activation. The delayed A tap is unshifted. |
| Cached Shift and live Right Alt | The tap combines both modifiers, then leaves Right Alt down. On a hold the cached modifier accompanies the initial action only. |
| Superkey down, Shift down, B down | Shift is the adjacent timeline entry. B reports with Shift and leaves the Superkey pending. |
| Superkey down, B down | The first action is selected and remains mapped while its position is held. A still held B follows on the next scan. If the Superkey had already been released it produces a tap and release first. |
| Interruption during a second or third press | Select the tap hold or double tap hold action respectively. A completed double tap uses the double action or two copies of the single tap when unset. |

`Superkeys/Superkey/Superkey.cpp:43..49,168..246,339..349` and `Superkeys/Actions/ActionsDriver.cpp:32..130,225..239` explain the press count, snapshot and injection. Right Ctrl, Shift and GUI replay as their left equivalents. Right Alt retains its side. Physical HID state keeps both sides distinct. The cache has one bit per Ctrl, Shift and GUI family. Releasing either side clears that bit even if the other is still held. A stock TODO near `hold()` reports a lost Shift despite the cache code. Verify actual release firmware behaviour before changing this quirk.

`Superkeys/Timeline/Timeline.cpp:38..125,133..196` checks adjacent pairs on insertion and stops after a finalisation. Releasing an intervening key exposes its successor for the next insertion. LED buttons and dynamic macros bypass insertion. Modifiers, modified keys from 256 through 7935 and layer shifts from 17450 through 17459 do not interrupt. The binary search in `ActionsDriver.cpp:141..188` misses layer locks in the unsorted table in `Superkeys/includes.h:92..114`, so they can interrupt. The stock live keymap mechanism in Kaleidoscope `key_events.cpp:87..96` maps an injected press at a valid address to subsequent held scans.

### Multiple pending Superkeys and paired input

At `8b362d0` the [ten entry timeline](../crates/keyboard-engine/src/roles/timeline.rs) is separate from the eight position dual use queue. `Superkeys/Timeline/Timeline.cpp:92..196,198..231` revisits adjacent pairs on insertion. A normal timeout or hold can fire while an older Superkey is pending. Interrupted and fast releases check for earlier Superkeys. The reporting pass stops after one finalisation or ordinary replay. Equal deadlines therefore produce separate reports in press order. The test uses indices 0 and 4 because code 53984 has a modifier low byte and does not interrupt its predecessor.

**Rapid release.** A letter deferred by an interruption used to disappear if released by the next scan. Stock Qukeys restores the held usage before the timeline removes its entry. See `key_events.cpp:54..62` and `driver/hid/base/Keyboard.h:266..330`. Rust emits a bounded tap for that short press. With a P Superkey held, the [paired USB tests](../keyboards/dygma/defy/neuron-wireless/tests/usb/sockets/lighting_wired/superkeys.rs) receive P, P with Q, P and finally empty. With P already released, the tests receive P, empty, Q, empty. Stock may combine transitions into fewer HID reports. No physical capture establishes exact spacing.

**Simultaneous input.** Defy 2.6.0 `src/mainDefy.cpp:431..437` runs communications after the keyboard loop. Communications `bd2d9b0` runs the two sides in `CommunicationsN2.cpp:606..614` and reads one packet per side through `common/Communications_side.cpp:224..254,271..315`. Kaleidoscope `device/dygma/keyboardManager/KeyboardManager.cpp:511..578` reads both snapshots and scans each row in column order 0, 15, 1, 14 through 7, 8. At `69cf5ce` the [bridge](../keyboards/dygma/defy/neuron-wireless/src/bridge.rs) combines the leading frames only when both sockets complete together, both carry changed key states and a Superkey is involved or its timeline is active. It still polls between slots and never waits for a peer. Other traffic retains alternating priority.

### Mixed bursts, duplicate bindings and saturation

The comparison uses the pinned Kaleidoscope source at `9b1fc45`. Paths below are relative to `src/kaleidoscope/plugin`. The [USB tests](../keyboards/dygma/defy/neuron-wireless/tests/usb/sockets/lighting_wired/superkeys.rs) cover 84 simulated sessions across both socket assignments, including 16 [HID host polling sessions](spis-timing.md#hid-host-polling). Run `cargo test --locked -p defy-core --lib` and `cargo test --locked -p dygma-neuron-wireless --test usb lighting`.

**Mixed bursts.** With a P Superkey pending and Shift held, scanning R, Q and then Shift up should leave Shift on both letters. Processing releases first lost that modifier. The [paired queue](../crates/keyboard-engine/src/keyboard/burst.rs) now reports Shift with R, Shift with R and Q, then both letters without Shift. Moving Shift up ahead of the letters exposes P for interruption. Rust reports the modifier release, then P, then P with both letters. The tests vary the preceding socket to check that dispatch priority cannot reverse the result.

**Eight events.** `Qukeys.h:211..218`, `Qukeys/KeyAddrEventQueue.h:37..49,78..105` and `Qukeys.cpp:61..79,109..152,235..325` count presses and releases. A pending dual use key followed by three complete taps already occupies seven entries. Pressing a fifth key fills the queue. The chord decision precedes forced primary resolution. Tests distinguish releases at 50 and 51 ms with a 50 ms threshold. Stock processes an event on reaching eight and another before reporting. The Rust queue advances on saturation, allows one reporting pass per completed paired slot and drains on later scans. It restores a queued usage for its release pass. Tests cover eight Shift presses and releases, reversing all 80 matrix positions before draining and reconnecting with pending events.

**Duplicate bindings.** `SuperkeysHandler.cpp:221..315`, `Superkeys/Superkey/Superkey.h:77..79`, `Superkeys/Superkey/Superkey.cpp:168..244` and `Superkeys/Actions/ActionsDriver.cpp:18..100` associate the gesture with its index. Two positions sharing an ordinary binding produce four edges and a double tap in either release order. Rust retains the first position and modifier snapshot, tracks each held address and wraps the count after 16 edges. A second press on the expiry scan refreshes the binding before timeout processing. A fast binding rearms at the second address and either release can finish it once earlier entries permit.

**Ten timeline entries.** `Superkeys/Timeline/Timeline.h:24` and `Timeline.cpp:38..81,92..196` limit insertion separately from Qukeys. Ordinary typing continues at capacity. An existing binding can still advance and releases free space. Stock enables a Superkey before attempting insertion. The consequences depend on the release and hold paths below.

### Qukey backlog and Superkey overflow

At `01bf48d`, the [keyboard queue](../crates/keyboard-engine/src/keyboard/burst.rs) uses the same eight timestamped events for dual use decisions and paired input. The [decision logic](../crates/keyboard-engine/src/roles.rs) checks subsequent events in order. It looks up the head on the current layer when processing it, so a pending layer shift can change the next key. The prior printable interval uses the original press time. A short chord no longer drains every deferred key as a tap within the deciding scan.

| Situation | Result in the offline tests |
| --- | --- |
| Q held, dual use P/Ctrl pressed as Q lifts | Q releases immediately. Ctrl appears after the strict 250 ms hold threshold. |
| Shift held in place of Q | Shift release waits behind P/Ctrl. The hold produces Shift+Ctrl, then Shift persists for the queued release pass and clears on the next scan. |
| Two events ahead of an unrelated letter release | The letter stays down through its release pass. A release bypasses exactly one unrelated pending event only for nonmodifiers. Modifier flags and layer shifts count as modifiers. |
| Dual use A/Ctrl followed by three complete taps and E down | The eighth edge forces A, then B is processed on the reporting pass. Six edges remain. The subsequent scans replay B up, C down and up, D down and up, then E down. |

See `Qukeys.cpp:61..79,109..152,167..325,335..344,472..481`. The overlap calculation preserves the promoted subtraction of two 16 bit timestamps. A 20 ms overlap from 65,530 to 65,550 ms at 80% yields a 62,284 ms delay across the wrap. The default hold timeout wins first.

**Prior interval fallthrough.** At `b1d16eb` the [queue regression test](../crates/keyboard-engine/src/keyboard/burst.rs) reproduces a source quirk in `Qukeys.cpp:203..214,233..246,304..325`. A recent printable key flushes the primary value. The loop then examines the shifted queue starting at index one while retaining the old head address and mapping. Rust checks that a second event exists before applying this decision.

With overlap compensation disabled, press A/Ctrl, B/Ctrl and C in consecutive scans, then release B/Ctrl and A/Ctrl. Resolving A leaves B down, C down, B up and A up queued. The prior interval flushes B. The next loop sees B up at index one and flushes the new head C with B's mapping. Only B remains visible after the releases drain. This is a prediction from the pinned source tested in Rust. There is no physical capture of this sequence.

The [Superkey timeline](../crates/keyboard-engine/src/roles/timeline.rs) keeps ten entries. A separate bounded table remembers the enabled binding, original address, modifier snapshot, press count and positions that remain down when insertion fails. See `SuperkeysHandler.cpp:221..315`, `Superkeys/Superkey/Superkey.cpp:133..206` and `Superkeys/Timeline/Timeline.cpp:38..81,198..222`.

* A normal overflow tap has no timeline timeout. Its count and modifier snapshot survive when the timeline drains. The next press and hold in the test yields Shift+S even after physical Shift has lifted.
* A fast overflow release sends Q before the older P tap because the missing address has no earlier entry. A subsequent press can enter the timeline once space is free.
* Holding either kind sends R at 11 ms with a 10 ms threshold. Releasing clears R. A fresh Q tap then works. Reset and Superkey map reload clear overflow state.

The [paired tests](../keyboards/dygma/defy/neuron-wireless/tests/usb/sockets/lighting_wired/superkeys.rs) exercise both assignments. The [ARM replay](spis-timing.md#mixed-superkey-interruptions) separately measures mixed interruptions. One paired frame supplies two Rust reporting passes. The model can issue intermediate HID reports during saturation. See [live remapping](history/bazecor-focus.md#live-remapping) for edits during gestures. Exact stock USB packet boundaries and physical timing remain unverified.

## Effect identity

The eleven indices below follow plugin order and `src/kaleidoscope_internal/LEDModeManager.h`. Higher numeric indices are ignored. Mode 0 is the startup default.

`LedModeSerializable/src/LedModeCommunication.h` suppresses layer mode when the host is absent. Command 21 starts with a little endian 32 bit ID, little endian 16 bit step, brightness and delay in milliseconds. Each `LedModeSerializable-*.h` serialiser appends its fields. The effect class name determines the ID.

| Focus | Class suffix | ID | Extra bytes | Neuron HEX address | Half BIN offset |
| --- | --- | --- | --- | --- | --- |
| 0 | Layer | `244792f5` | Layer, fade | `402b8` | `e58c` |
| 1 | RainbowWave | `e50aa21e` | None | `40418` | `e568` |
| 2 | Rainbow | `863116bf` | None | `4040c` | `e550` |
| 3 | Stalker | `6c702ae3` | Gap then RGBW | `3ecc0` | `e580` |
| 4 to 8 | SolidColor | `8c245e46` | RGBW for red, green, blue, white or black | `3ecbc` | `e574` |
| 9 | BatteryStatus | `e7b65707` | One unwritten byte | `3ecb8` | `e59c` |
| 10 | BluetoothPairing | `1f808ed4` | Paired channels, connected channel, advertising ID, side, erase flag | `40338` | `d60c`, `e5b0` |

The outgoing packet is zero initialised. Stalker writes offsets 9 through 12, but its pinned deserialiser reads offsets 10, 12, 14 and 16. Treat actual rendering as unresolved.

To repeat the offline Rust check, prepend `LedModeSerializable_` to each suffix and compute reflected CRC32 over the ASCII bytes without a terminator, polynomial `0xedb88320`, initial and final XOR `0xffffffff`. Search all four byte windows for each little endian ID in the address space decoded by `ihex` from `Wireless_neuron.hex` and in the raw `keyscanner.bin` from the same 2.6.0 release. The table gives hexadecimal locations. Mapper and Breathe IDs appeared only in the half at `e5bc` and `e55c`. A constant match alone cannot prove that an effect executes or that the two builds agree on its payload.

With the two published images present, the [pinned image test](../tools/neuron-inspect/src/package.rs) verifies their hashes and one location per ID in each image. It passed offline.

```sh
direnv exec . cargo test --locked -p neuron-inspect --lib lighting_mode_ids_in_both_releases -- --ignored
```

## Brightness continuation bit

The [QEMU brightness comparison](../qemu/connection-guest/src/brightness.rs) calls the release at 0x4409C. It supplies the ordinary effect owner zero, connector inputs, BLE state and LED enable flag. It replaces the local status LED calls and captures the outgoing packet before routing. All 8,192 payloads matched the Rust lighting encoder with the host marked available. The test covers 256 distinct sets of four brightness values and both values of each input and stack seed.

[KeyboardManager](https://github.com/Dygmalab/Kaleidoscope-Dygma/blob/9b1fc45010916327337cd3275094ed904bab3cbd/src/kaleidoscope/device/dygma/keyboardManager/KeyboardManager.cpp#L160-L183) clears the whole packet when LEDs are disabled. The enabled path calls updateBrigthness in Colormap-Defy.cpp at d81eb70. It declares a packet without initialisation. At 0x4009E the release reads the flags byte from its stack, changes only seven length bits and retains the high bit. Seeding that location set continuation for 2,048 enabled cases. The other 6,144 cases cleared it. This is a controlled demonstration of stack dependence. It does not estimate frequency or consequences on a real link. Rust sets continuation explicitly.

### Numeric mode narrowing

The [release serial comparison](https://github.com/mbwilding/keyboard/blob/0bbc045/qemu/connection-guest/src/tables/serial.rs) first disagreed on `led.mode 256`. The release loads the parsed low byte at `0x4951e` and checks that byte against the mode count at `0x490e8`. Rust now narrows before checking the range. Values 256, 257 and 266 select modes 0, 1 and 10. Values 267 and 65,535 leave the current mode and pending refresh alone.

The guest seeds 11 modes and three reserved effects. It substitutes the effect factory and physical refresh, preserving the parser, range check, mode index and next and previous handlers. All 514 numeric writes and 22 directional changes matched their readbacks with zero commit requests. Sending Bazecor's final `led.mode 0` also left the save deadline unchanged after each [profile](history/focus-storage.md#complete-serial-profiles). Standard replay now checks 9,060 queued pairs, or 9,296 with the public template. The host test covers all 65,536 decimal inputs. The dual socket test checks command 21 on both simulated halves.
