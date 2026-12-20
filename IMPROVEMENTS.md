# Improvements after replacement parity

Start these in a later session once the [replacement checks](PLAN.md#6-reach-replacement-parity) pass. Keep the compatible behaviour as a comparison point. Record the firmware revision, workload and measurements for each change.

## Immediate layer lighting

- [ ] Reproduce the asymmetric delay reported in the [third hardware trial](docs/physical-recovery.md#third-wired-rust-trial). Lighting feels instant on the half holding the layer key, while the opposite half lags. Test each half as the initiator and measure press and release separately. Check whether the remote update waits for that half's next status poll.
- [ ] Trace the time from a key transition to the active layer change, queued lighting update, receipt by each half and visible change on both halves and the Neuron. Distinguish physical lighting from the Bazecor Layer Lens window. Compare fade enabled and disabled, idle and busy USB, then wired, RF and mixed connections.
- [ ] Verify that switching remains immediate on both press and release under load. The [stock layer trace](docs/lighting-stock.md#momentary-layer-changes) uses preloaded maps and a mode update. Check the half’s 10 ms delay field and fade handling without assuming either causes the lag. Check queue delays, deliberate fades and refresh scheduling before changing them. Preserve user settings.
- [ ] Test rapid taps, nested momentary layers, toggles, release in either order and reconnect while held. Both halves must settle on the actual active layer, with no stale flash, lost release or delayed typing. Compare typical and worst observed delays against stock.

## Neuron status LED

- [ ] Stock 2.6.0 lights the Neuron green LED in normal operation and the Rust port leaves it off, reported after the [fifth wired trial](docs/physical-recovery.md#fifth-wired-rust-trial).
- [x] Identify the pins from the pinned image. PWM1 at `0x40021000` is the only PWM instance the released application references, at literals `0x3CF60` (interrupt handler) and `0x40C38`. The function at `0x40C04` stores the two pin arguments, three unused channels marked `0xFF`, the 125 kHz clock and the PWM1 base, matching `Status_leds::Status_leds(green, red)` in libraries `10edd2a`. Its only call, at `0x44412`, passes green `10` and red `9`. This is the `COMPILE_FOR_NEURON_2_HARDWARE_V1_1` mapping in tagged `src/common.h`, which also places the side resets on `P0.28` and `P0.29`. The Rust firmware already reads both reset inputs there and both halves registered in every wired trial. The driver inverts the duty cycle, so the LED is active low. Source evidence and a static binary trace only. The caller of `static_green` and its brightness were not traced because the Kaleidoscope submodule is not checked out at `9b1fc45`.
- [ ] Before driving `P0.10`, confirm that UICR NFCPINS on this unit selects GPIO. The tagged Makefile defines `CONFIG_NFCT_PINS_AS_GPIOS`, so stock startup programs that bit, and the [Embassy UICR handling](docs/startup.md#clock-power-and-pin-configuration) can only clear bits. No UICR word has been read from the device. Drive green through a low output or PWM, keep red off and match stock brightness, sleep and wireless behaviour.

## Asynchronous firmware

- [ ] Push a release for any held Lens gesture in `Keyboard::reconnect`, so a timed HID recovery cannot drop the release event, and decide whether the eight entry configuration event queue should coalesce rather than drop the oldest.
- [ ] Review USB control, both HID interfaces, both SPI sockets, lighting, storage, timers and wireless work for blocking waits or long executor turns. Prefer Embassy futures, hardware events, DMA and timers wherever practical. Keep short deterministic calculations synchronous.
- [ ] Bound work per poll and queue sizes. Preserve key transitions and protocol ordering. Coalesce superseded lighting updates only when the receiver can still reconstruct the final state. Keep DMA buffers owned until completion.
- [ ] Repeat the [contention replays](docs/history/focus-timing.md) with lighting updates, blocked USB endpoints, power changes and both sockets active. Compare rearming delays, input and release ordering, USB progress, queue pressure and idle power before and after. Keep simulated counts separate from physical time.

## Superkey modifier handling

- [ ] Verify [stock modifier caching](docs/lighting-stock.md#interrupted-superkeys-and-overlapping-modifiers) with both Shift keys held. Releasing one side clears the shared cache bit in the source. Compare Ctrl and GUI too. Recheck the stock comment about losing Shift on a delayed tap before deciding whether to track each side independently.

## Qukey rollover and backlog

- [ ] Compare the [stock prior interval fallthrough and timestamp wrap](docs/lighting-stock.md#qukey-backlog-and-superkey-overflow) with an immediate return after flushing the primary key and a wrapping 16 bit overlap calculation. Check for unintended substitutions when typing quickly. Keep the stock cases as regression fixtures.

## Superkey edits

- [ ] After parity, evaluate clearing stale [numeric Qukey aliases](docs/history/bazecor-focus.md#numeric-qukey-collisions) when the list shrinks. Check existing backups and both editor save orders before changing readback or modifier flags. See the [cold comparison](docs/history/focus-storage.md#cold-role-readback).

## BLE peer reconciliation

- [ ] Check [name suffix retention](docs/history/focus-storage.md#shorter-cached-device-names) before enabling Bluetooth. Compare clearing the cache on disconnect and clearing the unused suffix after a shorter response.

- [ ] Compare cancelling delayed metadata on a channel switch with binding each update to a verified connection and channel. Cover [stale cached fields](docs/history/focus-storage.md#channel-changes-before-metadata-expiry), disconnect, reconnect and partial name updates. Preserve bond references and keep stock behaviour as the offline baseline.

- [ ] After parity, compare [stock insertion order](docs/history/focus-storage.md#ble-peer-reconciliation) with removing stale references before assigning new ones. Preserve retained channel positions and require successful Peer Manager enumeration before considering removals. Test a full table with a single replacement and a restart during the save.

## Wireless mode selection

- [ ] Reproduce the [connector check stall](docs/connection.md#cable-change-stall) with a real cable transition after hardware approval. Compare a bounded return to USB sampling while retaining the BLE denial. Verify pending host replies, pairing, lighting, both connector orders and RF ownership before adopting a change.

## Pairing hold safety

- [ ] Before enabling any peer removal, require a fresh continuous press of 3,000 ms. Test clock wrap, entering the overlay mid hold, releases, repeated samples and mirrored keys. Keep the [stock early request](docs/connection.md#pairing-hold-timing) as an offline regression case.

## RF send failures

- [ ] Extend the [two confirmed rejection cases](docs/connection.md#confirmed-gateway-rejections) to disconnect and concurrency before enabling retries. The [stock queue](docs/connection.md#rf-transmission-and-routing) removes a packet even when the gateway returns an error. Test whether an error guarantees that nothing was accepted before retrying any command that could run twice.

## RF handshake releases

- [ ] Verify whether a cabled hand can leave [stale RF replies](docs/connection.md#rf-queues-during-cable-takeover) queued across unplug. Check delayed replies after probe submission before adopting the optional guard.

- [ ] Verify the [missing disconnect callback](docs/connection.md#missing-release-during-a-new-handshake) on actual halves after hardware approval. Preserve the other hand and any alternative path while releasing stale keys on a confirmed detach.

## Brightness packet framing

Check how the stock halves handle an unexpected continuation flag on the final brightness packet. The [released handler](docs/lighting-stock.md#brightness-continuation-bit) can inherit it from stack data. Keep synthetic packets deterministic.

## Independent hold and overlap preferences

- [ ] Evaluate removing the [stock link between minimum hold and Superkey overlap](docs/history/focus-storage.md#byte-setters-and-coupled-overlap) after compatibility work. First check older clients and partial restores that may depend on setting both together.

## One tap-hold engine and per key timing

Dual function keys (Qukeys) and Superkeys are one idea with two engines, two storage forms and two sets of timing settings. Merge them into one gesture engine with one entry type holding up to five actions, and keep the rollover handling of the dual function engine (overlap threshold, minimum prior interval), which Superkeys lack. Give each entry optional overrides of the global hold time, double tap window and overlap, so that one key, such as a space bar that holds after 144 ms, differs from the default. The owner deferred this on 20 December 2026; the [one view Configurator](PLAN.md#one-view-configurator) comes first and needs none of it.

This breaks stock gesture timing parity on purpose and changes the settings record, so convert the owner's record once, with no migration kept. Carry both engines' timing tests over to the merged engine before removing either, and measure the record size: an entry with overrides is larger than a packed key code, so cap the count per keyboard in the manifest.
