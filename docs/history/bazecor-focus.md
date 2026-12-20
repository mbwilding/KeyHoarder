# Defy Focus compatibility with Bazecor 1.13.0

The [host tests](https://github.com/mbwilding/keyboard/blob/0bbc045/crates/focus-protocol/tests/bazecor.rs) model Bazecor's serial requests using the Rust Focus parser in memory. They cover discovery, data dimensions and configuration round trips. They do not open a device or launch Bazecor. Passing the tests cannot establish USB timing, settings persistence, physical key actions, lighting, radio behaviour or a successful firmware update.

## Connection

* The [Defy Wireless device record](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/api/hardware-dygma-defy-wireless/index.ts#L24-L56) selects USB `35ef:0012`, 5 rows, 16 columns and 178 colour positions per layer.
* [Serial discovery](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/api/comms/serial/SerialAPI.ts#L53-L155) sends `hardware.wireless`, `hardware.layout` and `hardware.chip_id` with a two second timeout per request. The first two can return empty frames for Defy. Its device record supplies the model. The chip ID should match the application USB serial after case normalisation.
* [Device.addPort](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/api/comms/Device.ts#L126-L177) requests `help`. Each [serial request](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/api/comms/Device.ts#L200-L232) uses spaces between arguments and one LF at the end. The client splits responses on CRLF and consumes the callback when a line ends in a full stop. End even empty responses with `\r\n.\r\n`. Keep each command name on its own line. An unanswered command can leave a stale callback in front of the next response.
* [Capability detection](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/renderer/App.tsx#L63-L84) checks `version` independently of `help`. [Defy thresholds](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/versionRules.json#L23-L65) are 2.2.0 for Superkeys 2.0, 2.3.0 for Layer Lens and 2.4.0 for Combos, Autoshift and CapsWord. The prototype version remains below these thresholds. These UI features stay hidden even if a parser can store their data. Lens also requires raw HID overlay packets.

## Configuration

The [table replay](focus-timing.md) measures both sockets during seven table uploads and readbacks. The [dense typing cases](focus-timing.md#dense-typing-and-macro-playback) include active macro playback during colour map and Superkey transfers. The [binding cases](focus-timing.md#active-superkeys-and-combos) exercise a timed Superkey hold and a combo spanning both halves during colour and macro transfers. Host tests also check packet boundaries, interrupted requests, concurrent key transitions and macro replacement.

The [layout editor](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/renderer/views/LayoutEditor.tsx#L398-L505) reads decimal fields separated by spaces. If every custom value is 65535 the editor can write the defaults automatically. Opening the editor is therefore unsuitable for passive device inspection.

| Command | Fields in the 2.6.0 response | Interpretation |
| --- | ---: | --- |
| `keymap.default` | 160 | Two layers of 80 keys |
| `keymap.custom` | 800 | Ten layers of 80 keys |
| `keymap.onlyCustom` | 1 | Numeric flag |
| `palette` | 64 | Sixteen RGBW colours |
| `led.theme` | 534 | 178 legacy RGB triples with shared indices |
| `colormap.map` | 1780 | Ten layers of palette indices |
| `macros.map` | 2048 | Byte values |
| `superkeys.map` | 774 | 129 records of six words |
| `combos.map` | 289 | A count and 32 records of nine fields. [Short uploads](focus-storage.md#combo-uploads) replace missing fields with defaults. |

The [macro](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/api/parsers/macros.ts#L91-L136) and [superkey](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/api/parsers/superkeys.ts#L50-L79) editors also send short lists terminated by two zeroes. Each [combo](https://github.com/Dygmalab/Kaleidoscope-Dygma/blob/9b1fc45010916327337cd3275094ed904bab3cbd/src/kaleidoscope/plugin/CombosDygma.cpp#L767-L844) has six position bytes, layer, flags and action. Unused positions are 255. Bazecor can translate an older 225 field backup on restore. The tests use the current format.

## Live remapping

Bazecor 1.13.0 sends distinct sequences. In `src/renderer/views`, `LayoutEditor.tsx:685..697` writes `keymap.custom` and `keymap.onlyCustom`. `SuperkeysEditor.tsx:292..301` sends `superkeys.map` first and then those layout commands. `MacroEditor.tsx:240..245` writes macros, the layout and then Superkeys. Each completed command takes effect separately. The [gesture tests](../../keyboards/dygma/defy/neuron-wireless/tests/usb/lighting/remap.rs) replay both orders involving Superkeys with a tap and a Qukey pending together.

The comparison uses Kaleidoscope `9b1fc45` under `src/kaleidoscope`. The [two socket tests](../../keyboards/dygma/defy/neuron-wireless/tests/usb/sockets/lighting_wired/remap.rs) exercise both hand assignments. Run `cargo test --locked -p dygma-neuron-wireless --test usb remap` for 17 tests across 30 simulated sessions.

| State when the edit completes | Effect |
| --- | --- |
| Held letter, modifier or momentary layer | The existing action releases normally. Repressing uses the new value. |
| Pending Qukey or a letter queued behind it | Lookup uses the updated value at decision time. A replacement dual use mapping keeps the original press timestamp. A newly selected ordinary key can resolve on the next pass. |
| Pending Qukey converted into a Superkey | The Superkey hold timer starts when its press reaches the handler. |
| Unresolved Superkey with only the position remapped | Its original binding still decides the tap or hold. The next press uses the new mapping. |
| Pending gesture when any `superkeys.map` write completes | The gesture is cancelled, even if its own row was unchanged. Resolved holds, deferred ordinary keys and physical modifiers survive. |
| Readback or timing setting edit | The gesture stays live. An updated deadline uses its existing timestamp. |

**Layer selection.** `key_events.cpp:87..119` caches the action for a held address. `layers.h:85..94` and `layers.cpp:127..166,169..214` separately remember which active layer supplied each position. `plugin/EEPROM-Keymap.cpp:105..121,135..161` replaces the lookup function or writes values without rebuilding that selection. `plugin/Qukeys.cpp:334..344` looks up the selected layer again when resolving an address. In the regression test the upper key was transparent at activation. Editing it to Q while replacing the lower Qukey with S still gives S. Redundant activation changes nothing. Deactivation and reactivation select Q.

The [Focus parser](../../crates/keyboard-settings/src/lib.rs) accepts a complete newline terminated prefix of up to 800 key codes, preserves later positions and rejects malformed or oversized input. Readback remains 800 codes. It builds a transparency mask while parsing so the [keyboard](../../crates/keyboard-engine/src/keyboard.rs) can retain the previous layer choices across multiple edits without rescanning the table. Changing the active layers refreshes those choices. An interrupted line cannot partially apply an edit.

**Superkey reload.** `plugin/KeyRoleManager.cpp:356..368,544..602,623..673` rebuilds the bindings and converts stored Qukeys through the previous and current Superkey tables. Rust now stores the converted numeric code and reproduces the [first matching alias](#numeric-qukey-collisions). `plugin/SuperkeysHandler.cpp:53..83,102..143,297..315` resets the gesture objects on a table write. The stock timeline can retain entries for disabled objects (`plugin/Superkeys/Timeline/Timeline.cpp:133..195`). A later physical release may reach a replacement object. Rust deliberately removes cancelled gestures, including overflow state, so stale entries cannot block fresh input. This is a source comparison and simulated USB evidence. No hardware capture confirms those edge cases.

## Numeric Qukey collisions

The pinned Kaleidoscope source at `9b1fc45` treats a converted Superkey and an identical numeric Qukey as the same stored value. The original binding cannot be recovered from that value alone. The [conversion code](../../crates/keyboard-engine/src/entries/conversion.rs) and [alias table](../../crates/keyboard-engine/src/entries/aliases.rs) follow these rules.

* `plugin/EEPROM-Keymap.cpp:83..94,145..157` converts each incoming binding and substitutes the first matching Superkey on readback. `plugin/KeyRoleManager.cpp:143..245,249..309` keeps seven tap bits and one bit indicating any tap flags. The hold selects the modifier or layer. Bit eight on a left modifier selects the right side.
* `plugin/Qukeys.cpp:414..460` restores both flag bytes for a modifier hold and only tap flags for a layer hold. Without a match the flag marker alone adds no modifiers. The range search in `plugin/Superkeys/Actions/ActionsDriver.cpp:165..188` over `plugin/Superkeys/includes.h:93..101` finds momentary layer shifts and misses layer locks.
* `plugin/KeyRoleManager.cpp:419..465` registers up to 70 active rows, stopping at the erased record. Conversion can still inspect all 128 dynamic IDs. A modifier tap may register flags even though the keymap writer keeps its Superkey ID. A shorter rebuild overwrites only the compact prefix. Old entries remain searchable until overwritten.
* `plugin/KeyRoleManager.cpp:547..601,643..672` restores the first previous alias and then converts it against the new table. Rust combines the passes per position. CDC processes up to eight positions before yielding, keeps the previous keyboard map active during the work and finishes pending edits on reconnect. Settings remain in RAM.

The [simulated USB tests](../../keyboards/dygma/defy/neuron-wireless/tests/usb/lighting/tap_hold.rs) exercise both save orders. With rows `2052 2272 1 1 1 1` and `260 736 1 1 1 1`, the tap flags differ but both encode as `0xC095` (49301).

| Operation | Readback of the first three positions | Tap |
| --- | --- | --- |
| Write `49301 53981 53980` with both rows configured | `53980 53980 53980` | All send Shift+A |
| Replace the first two action words with `5 225` | `53980 53980 53980` | All send B |
| Write just `49301` again | `53981 53980 53980` | Ctrl+A, B, B |

Six tests across seven sessions also cover pending tap flags, the original hold deadline, layer holds, stale entries and a prefix edit with a role at position 799. Run `cargo test --locked -p dygma-neuron-wireless --test usb lighting::qukeys`. The evidence comes from stock source and Rust simulation. See [overlapping flagged taps](#overlapping-flagged-taps) for the stock HID modifier mask.

## Overlapping flagged taps

With a Shift+A Qukey tap, the order of presses determines whether Shift applies to B. Releasing B never restores a masked Shift. The table shows the state after each transition has settled. The final release clears the report in every case.

| Press order | Both held | Release the Qukey first | Release B first |
| --- | --- | --- | --- |
| Shift+A then B | A and B | B | A |
| B then Shift+A | Shift, A and B | B | Shift and A |
| Ctrl+Alt modifier hold then B | Ctrl, Alt and B | B | Ctrl and Alt |

In pinned Kaleidoscope `9b1fc45`, `key_events.cpp:49..62` distinguishes newly pressed keys from held keys. `driver/hid/base/Keyboard.h:145..206,266..317,428..465` rebuilds requested flags each pass and keeps the allowed mask across releases. The first new keyboard press resets the mask. Presses after a new nonmodifier in the same pass contribute additional flags. Modifier usages and their own attached flags bypass this filter.

`plugin/Qukeys.cpp:60..78,109..151,204..281,304..325` restores queued releases as held before flushing a single edge. A recent printable press forces the primary tap. Without that prior press, pressing the Qukey at 100 ms, pressing B at 120 ms and releasing the Qukey at 140 ms still waits at 145 ms. At 146 ms the tap emits Shift then Shift+A. The next pass emits A then A+B. The release restoration pass keeps A+B for one more scan.

The NKRO path sends a report without the last newly pressed usage before adding it. In libraries `10edd2a`, `KeyboardioHID/src/MultiReport/Keyboard.cpp:124..158` drops duplicates and releases old usages before changing modifiers. For Shift+A followed by plain A this produces Shift alone, an empty report, then A. The reverse order produces an empty report, Shift alone, then Shift+A.

Run `cargo test --locked -p dygma-neuron-wireless --test usb lighting::overlap`. The [five tests](../../keyboards/dygma/defy/neuron-wireless/tests/usb/lighting/overlap.rs) cover eleven simulated USB sessions with both release orders, duplicate usages, queued rollover and modifier holds. These are source predictions checked against Rust USB reports. No stock hardware capture was made. See [injected taps](#injected-taps) for the separate Superkey and macro paths.

## Injected taps

With a Shift+A Qukey held, a single Shift+B Superkey leaves Shift active. A Shift+B macro clears Shift on release. The table lists each changed keyboard report after the initial Shift+A. A remains physically held throughout.

| Injected action | Single Superkey | Macro tap |
| --- | --- | --- |
| B | A, A+B, A | A, A+B, A |
| Ctrl+B | Ctrl+A, Ctrl+A+B, Ctrl+A, A | Ctrl+A, Ctrl+A+B, Ctrl+A, A |
| Shift+B | Shift+A+B, Shift+A | Shift+A+B, Shift+A, A |
| A | Shift, empty, A | Shift, empty, A, empty, A |

In Kaleidoscope `9b1fc45`, `plugin/Superkeys/Superkey/Superkey.cpp:339..349` replays any cached physical modifiers. A tap flag on A does not populate this cache. `plugin/Superkeys/Actions/ActionsDriver.cpp:103..130,225..239,269..278` injects just the press for a single action. If the double tap action is absent, it injects two complete press and release pairs. Each Shift+B release then clears Shift.

`plugin/DynamicMacros.cpp:33..65,163..245,269..282,320..325` injects both edges of a tap and forces reports even with explicit reporting enabled. `key_events.cpp:49..62` routes the injected release to `driver/hid/base/Keyboard.h:344..367`, which clears the released flags and removes the usage. A macro that taps A then B therefore releases A before B and leaves it absent until the physical scan rebuilds it. `Runtime.cpp:39..51` clears the report after each cycle. `plugin/FocusSerial.cpp:35..60` processes the Focus trigger in the reporting hook.

Run `cargo test --locked -p dygma-neuron-wireless --test usb lighting::injected`. The [five USB tests](../../keyboards/dygma/defy/neuron-wireless/tests/usb/lighting/injected.rs) exercise 21 sessions, including both trigger paths, duplicate usages, explicit reporting, double tap fallback and a Ctrl+Alt hold. This compares source predictions with Rust reports. Stock playback blocks. Rust keeps scanning, clears duplicate suppression on macro replacement or completion and recognises a fresh press after physical release during a wait. The two wait cases test Rust behaviour. Report timing and simultaneous physical modifier changes at a Superkey deadline remain unverified. See [macro keyboard reports](#macro-keyboard-reports) for separate down and up instructions.

## Macro keyboard reports

The Rust [macro keyboard](../../crates/keyboard-engine/src/macros/keyboard.rs) keeps the working keyboard state separate from the last published state. It records presses and releases by HID usage, including releases with no matching macro press. This lets normal matrix scans continue during a wait without exposing a partially assembled chord. Several presses of one usage set the same bit. One release clears it.

### Instruction behaviour

The pinned Kaleidoscope source at `9b1fc45` defines the following rules in `plugin/DynamicMacros.cpp:33..65,163..282,320..325`. Bazecor's [macro editor codec](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/api/parsers/macros.ts#L7-L135) handles a subset. The explicit sequences below use raw Focus bytes.

| Opcode | Effect on keyboard reports |
| --- | --- |
| 3, 4 | Down or up with a flag byte followed by a usage byte. Up uses its own flags, even when they differ from down. |
| 6, 7 | Down or up with a single usage byte. Releasing a usage alone can leave an applied modifier latched. |
| 9, 10 | Select explicit or implicit mode. Neither sends a report. Playback starts in implicit mode. |
| 11 | Publish accumulated changes. Even an unchanged report can apply a modifier for subsequent keys. |
| 5, 8, 12, 13 | Tap or sequence. Each tap forces reports in either mode. The zero sequence terminator also forces a send. |
| 0 | Return to the runtime. It sends pending changes before clearing the working report. The next scan rebuilds physical holds. |

The injected release path in `key_events.cpp:49..62,124..132` calls `driver/hid/base/Keyboard.h:344..367`. It removes the usage, clears the specified flags and cancels matching nonmodifier requests. A later raw modifier release cannot revive a cancelled request. The allowed mask persists across cycles. See `Keyboard.h:145..218,266..317,428..539` and `Runtime.cpp:39..51`. Stock publishes the chord without the last new usage and then with it. Libraries `10edd2a` in `KeyboardioHID/src/MultiReport/Keyboard.cpp:124..158,234..276` split modifier transitions and suppress duplicates.

The following reports start with Shift+A already held. Each sequence includes the eventual physical rebuild. A comma separates consecutive changed reports.

| Macro bytes including END | Changed reports |
| --- | --- |
| `9 6 5 10 7 5 0` | A |
| `9 6 5 0` | A, A+B, A |
| `9 6 5 6 6 11 7 5 7 6 11 0` | A, A+B, A+B+C, A |
| `7 4 0` | Shift, Shift+A |
| `4 8 4 0` | Shift, empty, A |
| `11 6 5 7 5 0` | Shift+A+B, Shift+A, A |

Caps Word in `plugin/CapsWordDygma.cpp:71..123,263..347` adds Shift on letter down. Up keeps the original operand. With Caps Word active, plain B down and up therefore leave Shift+A, while explicit Shift+B down and up leave A. A sequence terminator can end the word before the no key check. Rust uses the macro start time for Caps Word across waits, retains newer physical activity and checks expiry again after playback.

### Offline comparison

* The [independent Rust model of the stock code](../../crates/keyboard-engine/src/keyboard/macro_reports.rs) checks 65,536 combinations of three edges, eight report boundaries and two fixed physical actions. Another 2,048 deterministic programs mix implicit and explicit sends over sixteen edges. These tests compare ordered keyboard reports with a source model. They do not execute the vendor firmware.
* The [macro instruction tests](../../keyboards/dygma/defy/neuron-wireless/tests/usb/lighting/macro_keys.rs) and [explicit report tests](../../keyboards/dygma/defy/neuron-wireless/tests/usb/lighting/explicit.rs) cover 78 emulated USB sessions. They exercise physical and Focus triggers, the converted Shift+A tap and Ctrl+Alt hold, shared modifiers, usage collisions, Caps Word, waits, map replacement and a 40 key chord.
* Run `cargo test --locked -p defy-core --lib keyboard::macro_reports` and `cargo test --locked -p dygma-neuron-wireless --test usb -- lighting::macro_keys lighting::explicit`.

Stock blocks while playing a macro. Rust processes bounded steps, so a new physical input, replacement or USB reset can arrive during playback. Tests for these asynchronous cases check Rust behaviour. Exact hardware timing, nonkeyboard plugin actions and nested playback are outside this comparison. Keep bounded program validation and reject absent IDs. Stock's `plugin/DynamicMacros.h:44` and `plugin/DynamicMacros.cpp:91..159` use a smaller index cache than the range of editor IDs. Stale and out of bounds reads are unsuitable compatibility targets.

## Mixed macro reports

The stock loop sends keyboard and consumer reports before the mouse report. A mouse instruction can therefore publish a pending keyboard group or latch a modifier from a physically held Qukey. A release can temporarily clear a physical mouse button. A second down on the same button still requires only one release. The Rust [playback state](../../crates/keyboard-engine/src/macros.rs) tracks five buttons and four consumer slots separately from keyboard usages.

* At `2fa34ea`, `src/mainDefy.cpp:353..381` registers DynamicMacros, Focus and MouseKeys. Kaleidoscope `9b1fc45` in `plugin/DynamicMacros.cpp:33..44,177..186` calls the keyboard then mouse drivers. `plugin/MouseKeys.cpp:51..84,110..180` updates the button bits and resets motion timers on a new direction. Even a long wait inside the macro does not advance the fixed cycle timestamp past the strict motion or wheel threshold in `Runtime.h:120..125`. Physical motion remains asynchronous in Rust.
* `key_events.cpp:26..47` adds consumer usages on press. The release does not remove them. `driver/hid/base/Keyboard.h:192..219` publishes consumer slots after keyboard usages and clears them at cycle end. Libraries `10edd2a` in `KeyboardioHID/src/MultiReport/ConsumerControl.cpp` fill the first free slot, including duplicates, and discard further presses once all four are occupied. `MultiReport/Mouse.cpp:111..140` clears released button bits and suppresses unchanged reports with zero movement.
* The warp code in `plugin/MouseKeys/MouseWrapper.cpp:38..42,62..97` computes a destination. However, `driver/hid/Keyboardio.h:33..39` uses `keyboardio/AbsoluteMouse.h:65..70` which inherits `base/AbsoluteMouse.h:27..42` with an empty `moveTo`. The [captured descriptor](../defy-2.6.0.md#device-observations) also has no absolute pointer report. Keep warp and warp end silent on this target.

The [mixed USB tests](../../keyboards/dygma/defy/neuron-wireless/tests/usb/lighting/macro_mouse.rs) check 21 simulated sessions including both triggers, explicit and implicit reports, held physical buttons, consumer capacity, warp, motion and scrolling. Run `cargo test --locked -p dygma-neuron-wireless --test usb lighting::macro_mouse`.

## Macro backpressure

In libraries `10edd2a`, `KeyboardioHID/src/hidDefy.cpp:55..73,101..145,154..173` configures an 8,000 byte TinyUSB FIFO with overwrite enabled. While mounted or connected over BLE, `SendReport_` writes the report header and payload separately without checking the counts. At `2fa34ea`, `src/mainDefy.cpp:539..554` calls `SendLastReport` from `yield`. Connected BLE takes priority over USB. Successful submission advances the FIFO. Initialised but disconnected BLE or suspended USB without initialised BLE can also discard queued data. A prolonged stall can overwrite part of a report.

The [HID queue](../spis-comparison.md#hid-queue-and-pending-writes) holds 8,000 bytes. Macro playback and periodic mouse motion retain a 16 report window. [Housekeeping](../../crates/usb-composite/src/lib.rs) pauses playback until ten slots are free, or eleven with unpublished keyboard edits. Six cover four keyboard transitions, consumer and mouse. The extra slot covers a Lens notification that also publishes hidden edits. Four remain available for a physical scan. Key deadlines, SPI and Focus continue. Independent physical traffic can still trigger the existing release recovery if the queue fills. This deliberately avoids reproducing stock byte overwrite.

With polling blocked, twenty explicit groups previously produced only five recovery reports. The mixed tests now receive all 81 expected reports in order after polling resumes and read `macros.memory` during the stall. A separate test counts 30 B presses across a physical Shift+A release and checks that A stays released. Reset discards paused playback. These are simulated endpoints. Physical USB timing remains unverified.

## Nested macros and OneShot

At `2fa34ea`, `src/mainDefy.cpp:353..381` registers DynamicMacros and Focus before OneShot. The plugin paths below refer to Kaleidoscope `9b1fc45`.

* `plugin/DynamicMacros.cpp:33..65,163..282,320..325` routes injected keys through `key_events.cpp:124..132`. A down, tap or full key sequence can call another macro. An up never starts it. The child shares the current HID state and starts in implicit mode with zero interval. Returning leaves the caller's mode, interval and sequence cursor intact. A caller tap forces a send after the child, even if the parent is explicit. A child END does not flush or clear the report.
* `Runtime.cpp:39..51` clears the keyboard after each cycle. Physical playback happens before the final report. `plugin/FocusSerial.cpp:35..53` dispatches Focus before OneShot restores modifiers. Thus an earlier OneShot Shift tap followed by a macro B tap sends empty, B, empty, Shift and finally empty. A hidden B down with no send instead meets Shift at the final report. A modifier activated earlier in the same scan can already be present during playback.
* `Kaleidoscope-Ranges.h:24..31` assigns `0xC001..0xC008` to modifiers and `0xC009..0xC010` to layers. `plugin/OneShot.cpp:27..34,57..204,245..263` ignores injected OneShot operands. The shared wrapping clock uses strict thresholds of 250 ms for holds and 2,500 ms for expiry and double taps. Double tapping leaves the pressed flag set while sticky. A third press clears it on release. Ordinary physical keys consume released OneShots after reporting. `plugin/AutoshiftDygma.cpp:278..325` consumes them immediately after a resolved tap.
* Each normal END requests cancellation only if no OneShot is pressed. Stock applies it after the outer cycle report. Rust defers cancellation to the outer return, including an empty root at ID zero. A held or sticky OneShot protects the other active entries. The [OneShot state](../../crates/keyboard-engine/src/keyboard/oneshot.rs) restores modifiers after playback and releases layers through the existing momentary layer handling.

The [Rust player](../../crates/keyboard-engine/src/macros.rs) stores up to 128 frames without recursion. Forward child lookup shares the eight step polling budget. Active cycles and invalid child calls skip the child and retain the caller edge. Returning frees that ID for another call. The 63 entry stock cache in `plugin/DynamicMacros.h:44` cannot safely represent every editor ID. Full depth and cycle handling are Rust safety tests. Stock blocks in delays. Physical input, map replacement and USB reset during a wait are asynchronous extensions.

The [nested tests](../../keyboards/dygma/defy/neuron-wireless/tests/usb/lighting/nested.rs) cover 27 simulated USB sessions. The [OneShot tests](../../keyboards/dygma/defy/neuron-wireless/tests/usb/lighting/oneshot.rs) cover 57 more, including all eight modifiers, all eight layers across a three second child wait, hidden reports, empty playback, rollover and USB reset. Run `cargo test --locked -p dygma-neuron-wireless --test usb -- lighting::nested lighting::oneshot`. These checks compare ordered reports with source expectations and exercise Rust safety behaviour. They do not execute the vendor image.

## Injected layer actions

The tagged Defy application at `2fa34ea` uses Kaleidoscope `9b1fc45`. In `plugin/DynamicMacros.cpp:33..55,202..255`, a key edge passes through the plugins and `Layer.eventHandler` before the optional HID send. Injected events bypass the Qukey queue, Superkey timeline and OneShot processing. `plugin/IdleLEDsDefy.cpp:129..140` still sees the activity. A layer operation inside an explicit group changes lookups and notifies Lens immediately. A tap forces the pending keyboard group to publish, even when the layer action itself is silent.

Only a flags byte of `0x44` reaches the layer handler. The [decoder](../../crates/keyboard-engine/src/layout.rs) follows `key_defs_keymaps.h:23..38` and `layers.cpp:60..121,132..228`. The low byte selects the action.

| Byte | Down | Up |
| --- | --- | --- |
| 0 to 41 | Toggle the target. Zero only activates. | No change |
| 42 to 83 except 75 and 76 | Activate target minus 42 | Deactivate target minus 42, even without a preceding down |
| 75 | Remove the most recently activated layer | Activate the current top plus one |
| 76 | Activate the current top plus one | Remove the current top, even if the down failed |
| 84 to 255 | Move to the specified byte minus 84, falling back to zero for unavailable layers | No change |

Moves always notify, including repeated moves. Unavailable activations and redundant changes are silent. Removing a lower layer still reports the top. The live mapping of an already held key survives a change. A numbered physical shift can reassert the layer after playback. A held OneShot layer does not repeat. The [USB writer](lighting-hid.md) preserves the notification before a keyboard report from the same injected edge.

Normal END leaves unmatched layer changes in place. Rust also allows a USB reset or a replacement macro table during a wait. [Cancellation](../../crates/keyboard-engine/src/keyboard/macro_layers.rs) unwinds outstanding temporary layer changes and retains moves and toggles. A subsequent scan restores physical layer holds even when playback never published a keyboard report. Stock blocks during waits. The Rust order list only reads live entries and returns top zero for an empty list. It avoids stale entries and out of bounds reads in the original removal and empty stack paths.

The independent source model checks 11,264 cases across all 256 low bytes, both edges and all starting top layers in both keymap modes. The [14 USB tests](../../keyboards/dygma/defy/neuron-wireless/tests/usb/lighting/macro_layers.rs) cover 59 simulated sessions including nested calls, Focus and physical triggers, layer state readback, colour refresh, interrupted waits and all 81 packets in a stalled mixed burst. Run `cargo test --locked -p defy-core --lib macro_layers` and `cargo test --locked -p dygma-neuron-wireless --test usb lighting::macro_layers`. No stock image or device was run.

## Lighting and Layer Lens

[Bazecor v1.13.0](lighting-bazecor.md) edits physical colours through Focus over CDC. The [stock lighting pipeline](../lighting-stock.md) translates settings into palette, layer, mode and brightness packets for the halves. [Layer Lens](lighting-hid.md) consumes gestures and layer indices on raw HID report 5. Bazecor renders the on-screen colours from a backup. A correct on-screen layer does not prove that the halves received a lighting update.

| Path | Rust today | Remaining work |
| --- | --- | --- |
| Focus settings | [Partial writes and legacy aliases](../lighting-stock.md#partial-edits-and-legacy-aliases) support complete RGBW entries, index pairs and RGB triples. | Verify legacy colour readbacks on hardware after recovery approval. Preserve the extra editor slot. |
| Brightness and effects | Wired defaults are 255 and wireless defaults are 125. Numeric modes 0 to 10, [next and previous](../lighting-stock.md#effect-selection) through Focus or physical keys, and fade feed the bridge. | The [LED toggle and disabled state](../lighting-stock.md#led-toggle) passed offline. Check physical output, animation synchronisation, ownership and sleep. |
| Idle timers | [Idle lighting and side sleep](../lighting-stock.md#automatic-idle-lighting-and-side-sleep) use all four volatile settings. Both socket assignments passed [wake tests for delayed keys, combos and macros](../lighting-stock.md#idle-activity-during-key-processing). | Verify physical half sleep, wake and the first key after recovery. RF and BLE remain open. |
| Wired lighting | [Asynchronous delivery](../lighting-stock.md#asynchronous-wired-delivery) handles both hands, command 28 retries, reconnect, mode requests and brightness. | Verify timing, physical rendering and the two receiver compatibility choices on stock halves after recovery approval. |
| Lens | [Automatic USB reports](lighting-hid.md#rust-usb-delivery) cover initial state, layer changes and mapped gestures. The [burst tests](lighting-hid.md#bursts-during-colour-transfers) check exact ordering and overload recovery during colour edits. Host output remains separate. | Verify actual rendering, synthetic releases, debounce and wake behaviour after recovery approval. Keep the prototype version truthful. |

Run `direnv exec . cargo test --locked -p dygma-neuron-wireless --test usb lighting`. The [offline tests](../../keyboards/dygma/defy/neuron-wireless/tests/usb/lighting.rs) exercise the editor's save order and full readbacks, including both halves' layer layouts. They confirm the active layer via Focus when a momentary key is pressed and released. They check exact Lens reports from mapped key edges, timers and Focus edits, including blocked HID and reset recovery. Separate [bridge tests](../../keyboards/dygma/defy/neuron-wireless/tests/usb/sockets/lighting_wired.rs) check automatic wired delivery. The [effect ID check](../lighting-stock.md#effect-identity) additionally uses both published release files.

## Backup and restore

[Backup.Commands](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/api/backup/Backup.ts#L173-L264) filters the [89 captured names](../../fixtures/defy-usb/focus-help.txt) by substring, adding `led.brightnessUG` if absent. This selects 44 names, including `wireless.rf.syncPairing`. That [stock command](https://github.com/Dygmalab/NeuronWirelessLibs/blob/10edd2a74eda112bb76fdafa1a11aa5d4a3a0136/RF_manager/Radio_manager.cpp#L122-L133) sends an RF address even without arguments. The tests deliberately exclude it and exercise the 43 remaining settings. Do not replay the help list against a physical keyboard.

[Bazecor restore](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/api/backup/Backup.ts#L378-L444) checks supported commands again, moves superkeys ahead of the custom map, trims values and finishes with `led.mode 0`. [Device.command](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/api/comms/Device.ts#L281-L311) can return cached arguments after writes. The tests read back every field directly from the receiving Rust parser to avoid treating a cached value as validation.

Run the synthetic tests with `cargo test --locked -p defy-core --test bazecor`. To check the existing private export, set `DYGMA_BACKUP` to its local path and run the following from the repository root.

```sh
cargo test --locked -p defy-core --test bazecor private_backup_in_memory -- --ignored
```

On 18 December 2026 the optional test passed against the private export in memory. It expects the existing 36 entry format, skips the pairing action and compares the other 35 settings numerically in memory. It does not print values, restore the keyboard or certify wireless bonds. Keep the export out of Git.

## Legacy Rust client

The [loopback test](https://github.com/mbwilding/keyboard/blob/0bbc045/tools/legacy-focus/harness.rs) uses the original [dygma-focus 0.5.1 API](https://github.com/mbwilding/keyboard-focus/blob/c5fe46e7977a522d292b0e022c5195c177f890dc/crates/focus/src/api.rs), types, helpers and derive macro. The [POSIX client](https://github.com/mbwilding/keyboard-focus/blob/c5fe46e7977a522d292b0e022c5195c177f890dc/crates/focus/src/lib.rs#L83-L105) owns a private TTY and asserts DTR when opening it. The test supplies a Rust byte queue in place of that transport. No port discovery, serial opening or modem control occurs. All dependencies are test only. The separate manifest keeps a local source checkout optional for the main workspace.

On Unix, use the following from the repository root. Clone only if absent. Keep the local reference clean at the indicated revision. Use rustfmt with `--config skip_children=true` on the harness to avoid formatting upstream files.

```sh
git clone https://github.com/mbwilding/keyboard-focus.git official/dygma-focus
git -C official/dygma-focus checkout --detach c5fe46e7977a522d292b0e022c5195c177f890dc
cargo test --locked --manifest-path tools/legacy-focus/Cargo.toml
```

On 18 December 2026 the six original helper tests and seven loopback tests passed. Client reads split at 1, 64 and 1024 bytes all decoded the same settings. The client makes 37 reads for 36 names because it tries two palette formats. It reads 16 RGBW colours. The nondefault restore writes 35 settings. Its later palette and map writes refresh the effect and clear the earlier legacy theme in cycle mode. The test checks this exception and all remaining settings. A separate seven byte loopback test checks prefix writes and shared LED indices.

The client can report success when `keymap.default` stays read only or when large byte settings lose precision. For example, stock and Rust both store `superkeys.repeat 256` as zero and `led.fade 257` as one. Later settings can still change. Verify each value after a restore. The private export also passed an independent round trip across an emulated USB reset. With the same local environment variable set, run the following.

```sh
cargo test --locked -p dygma-neuron-wireless --test usb private_backup_over_emulated_cdc -- --ignored
```

## Commands outside help

| Query | Evidence and behaviour |
| --- | --- |
| `upgrade.isReady` | The [upgrade plugin](https://github.com/Dygmalab/KaleidoscopePluginKeyScannerUpgrade/blob/c6af0e86c28c59ee8061fa55f5dbd284c51723d1/src/Upgrade.cpp) reports its flashing flag. Rust returns false. |
| `wireless.battery.forceRead` | The old client sends it without waiting. The [pinned battery handler](https://github.com/Dygmalab/NeuronWirelessLibs/blob/10edd2a74eda112bb76fdafa1a11aa5d4a3a0136/Battery_manager/Battery.cpp) has no matching handler. Rust returns an empty frame and sends no request. |
| `hardware.sideLeft`, `hardware.sideRight` | The [keyboard manager](https://github.com/Dygmalab/Kaleidoscope-Dygma/blob/9b1fc45010916327337cd3275094ed904bab3cbd/src/kaleidoscope/device/dygma/keyboardManager/universalModules/Focus.cpp) reads device IDs. Rust returns 0 for unknown, 1 for wired left and 2 for wired right. |
| `bootloader.reboot` | [Rust extension](../n2-reboot.md). Disabled by default. Keep this separate from any client update procedure. |

## Coverage and remaining work

With factory information supplied, the [inventory test](../../crates/keyboard-settings/src/tests.rs) checks all 89 stock names. The Rust image advertises 77. Help describes available protocol handlers. It cannot establish whether a physical action works. Never replay the list against a keyboard.

The remaining 18 names from the first comparison break down as follows.

| Group | Names | Added to help | What the prototype does |
| --- | ---: | ---: | --- |
| [Storage](focus-storage.md) | 3 | 3 | Models the released slice order and logical EEPROM length. Returns an unsealed CRC pair and accepts no raw writes. |
| [Hardware](focus-hardware.md) | 2 | 2 | Reports the initial side power flag without driving reset pins. Caches the scan interval and queues command 11 for wired peers. No scan rate change has been established. |
| [Updater](focus-upgrade.md) | 12 | 1 | Reports no cached upgrade connection. Keeps the other eleven names out of help. Discards binary writes and refuses to validate, reset, erase or jump. |
| [Pairing](focus-hardware.md#wirelessrfsyncpairing) | 1 | 0 | Ignores the request. The original can alter the address stored on each half. |

The original client author reported unsuccessful calls during earlier testing. The exact firmware build and affected commands were not established by the offline tests. Treat the code paths and emulated responses as separate evidence from observed device behaviour.

* Ordinary builds keep configuration in RAM. It survives USB resets while powered. Power loss or a CPU reset discards changes. `settings.valid?` reports true only once the image state is saved. The [host settings image](focus-storage.md#host-settings-images) exercises layout, sealing and cold starts in RAM. The `first-save` build writes the pages once through `settings.save confirm`, and the [fifth wired trial](../physical-recovery.md#fifth-wired-rust-trial) restored all 43 settings from flash after a power cycle.
* The keyboard uses custom keymaps, layer actions, combos, macro playback, Auto Shift, Caps Word, Qukeys, Superkeys and relative pointer actions. The [Superkey release tests](../lighting-stock.md#superkey-release-timing) cover sparse scans and repeat presses. The [Qukey queue](../lighting-stock.md#qukey-backlog-and-superkey-overflow) counts eight press or release events and advances one event per reporting pass, with extra flushes at capacity and during stock prior interval fallthrough. [Interrupted Superkeys](../lighting-stock.md#interrupted-superkeys-and-overlapping-modifiers) replay cached modifiers and preserve the order of a subsequent ordinary press. The separate [ten entry timeline](../lighting-stock.md#multiple-pending-superkeys-and-paired-input) covers overlapping deadlines and rapid releases. [Mixed bursts and duplicate bindings](../lighting-stock.md#mixed-bursts-duplicate-bindings-and-saturation) have simulated coverage. [HID spacing and SPI rearming](../spis-timing.md#mixed-superkey-interruptions) were measured offline with both sockets active. Excess Superkey holds and fast releases have paired USB coverage. [Live remapping](#live-remapping) has simulated coverage. [Numeric role collisions](#numeric-qukey-collisions) have source and USB simulation coverage. The [modifier mask tests](#overlapping-flagged-taps) cover ordinary presses and both release orders. [Injected taps](#injected-taps) have source and simulation coverage. [Macro keyboard reports](#macro-keyboard-reports) match the tested stock sequences for held flagged Qukeys. [Mixed macro reports](#mixed-macro-reports) cover mouse buttons, consumer slots and the inactive absolute pointer. [Nested macros and OneShot](#nested-macros-and-oneshot) have source and USB simulation coverage. [Injected layer actions](#injected-layer-actions) have source and USB simulation coverage. [Macro overlay gestures](lighting-hid.md#overlay-gestures-during-macro-playback) have timing and delivery tests. [Saved Superkey overlays](lighting-hid.md#saved-superkey-overlays) keep explicit releases on delayed taps.
* Wired battery levels and status depend on received packets. Missing samples return empty frames. [Side versions always report zero](focus-hardware.md#released-hardware-handler). The ARM application reads chip information from FICR.
* Lighting, idle and radio settings round trip in memory. Physical lighting, Layer Lens, sleep behaviour, RF, Bluetooth, pairing, stock updates and live Bazecor operation remain unverified or incomplete. Prototype version gating still applies.

## Serial callbacks after a timeout

The pinned [Device constructor](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/api/comms/Device.ts#L47-L59) starts an empty queue and a 5,000 ms timeout. [Request timeout](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/api/comms/Device.ts#L200-L232) rejects the outer promise. The queued resolver remains until [a terminated reply](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/api/comms/Device.ts#L140-L164) consumes it. Closing clears the cache but does not explicitly empty the callback array. [DeviceContext](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/renderer/DeviceContext.tsx#L228-L291) can create a new object during discovery or attach a port to the supplied object. Distinguish fresh clients from reuse.

The [USB test](https://github.com/mbwilding/keyboard/blob/e65d60f/keyboards/dygma/defy/neuron-wireless/tests/usb/sockets/journal/profile/serial.rs) blocks the CDC reply to each of 43 synthetic setters separately. A Rust queue models one awaited request at a time, excluding cache hits and concurrent polling. In 43 late delivery cases the next callback was already queued when the acknowledgement arrived. The late frame consumed the expired resolver and subsequent replies matched. In 43 reset cases the acknowledgement disappeared. Retaining the queue caused every subsequent setter reply, the final mode acknowledgement and the CRC reply to reach the previous expired resolver. The model counted 989 additional timeouts across these 43 runs.

All 86 runs saved the expected image. A fresh queue received help correctly. This models a missing reply after the command was processed. [Cached retries](focus-storage.md#cached-restore-retries) model a missing setter instead. An application timeout alone cannot distinguish these outcomes. No serial device or Bazecor process ran.

### Overlapping replies

[BatteryStatus](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/renderer/modules/Battery/BatteryStatus.tsx#L139-L165) checks the sending flag at poll entry. [Backup](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/api/backup/Backup.ts#L242-L259) awaits each command. The overlap test assumes two independent callers with requests in flight. It does not establish that the UI normally schedules them together.

A simulated left half reported level 63 over SPI. Each of 43 backup reads shared a CDC packet with the battery query in both orders, with and without an expired resolver at the head of the queue. All 172 USB reply pairs arrived in the correct order. In 43 stale cases with the backup query first, its callback received the battery value while the battery callback timed out. Reversing the order misdirected the backup data to the battery callback. With a clean queue both responses reached their intended recipients.

The offline export checker rejected a single 63 in place of any of the six full tables. Substituting 63 for brightness 41 passed validation and restored 63 after cold start. A valid export alone cannot establish which value was intended.

### Partial help responses

The [serial parser test](https://github.com/mbwilding/keyboard/blob/e65d60f/keyboards/dygma/defy/neuron-wireless/tests/usb/sockets/journal/profile/serial.rs) uses the 1,347 byte help frame from simulated Embassy CDC. It models the pinned delimiter parser splitting CRLF, accumulating complete lines on the Device object and resolving the oldest callback on a line ending in a full stop.

Each of 1,346 nonempty incomplete prefixes timed out. Delivering the remaining bytes on the same stream cleared the expired callback and let a second request receive its own response. Attaching a fresh delimiter parser to the same client discarded the incomplete line but kept the callback. In 1,292 cases earlier complete lines were also retained. The next complete help frame went to the expired resolver in every reuse case. A new client accepted the entire frame. These outcomes assume no cleanup outside the pinned methods.

The USB simulation separately reset after each of 21 full packets with the remaining reply blocked. No old bytes appeared on reconfiguration. A fresh help query returned the original body in every case. Reusing a host callback queue across reconnect is distinct from firmware sending stale bytes.

### Partial numeric replies

The same [USB test](https://github.com/mbwilding/keyboard/blob/e65d60f/keyboards/dygma/defy/neuron-wireless/tests/usb/sockets/journal/profile/serial.rs) blocked a synthetic saved profile at every complete 64 byte packet before the end of each numeric reply. The fixture has 96 such boundaries for macros, 62 for keymap, 28 for Superkeys, 9 for combos, 3 for palette and 66 for colours.

At all 264 boundaries the client timed out after five simulated seconds. Without a reset, a CRC request waited behind the unfinished response. Once unblocked the expired resolver received the exact complete table, then the waiting CRC callback received the correct reply. With a reset at each boundary the device discarded the pending response. A fresh parser received the intended table and the reused client delivered it to the expired resolver. No save requests occurred in these 528 runs and the saved bytes were unchanged.

### Independent reads after overlap

The USB test now covers left battery levels 0, 1, 63 and 100, both request orders and both initial queue states. Across all 688 pairs the simulated Neuron supplied the correct frames. With a stale resolver and the backup query first, 166 of 172 misdirected replies differed from a direct repeat read. Six happened to equal the correct setting.

A separate inspector test uses its own synthetic export. Each column below counts substitutions across all 43 settings. The inspector uses a different initial profile from the USB test.

| Battery value | Same value | Changed and passed validation | Rejected |
| ---: | ---: | ---: | ---: |
| 0 | 6 | 29 | 8 |
| 1 | 7 | 28 | 8 |
| 63 | 0 | 30 | 13 |
| 100 | 1 | 29 | 13 |

The [export comparison](focus-storage.md#comparing-independent-exports) identified the correct field in all 116 changed profiles that still passed live readback, RAM save, cold restart and both stock startup models. No comparison can reveal the origin of an identical value. These controlled substitutions do not estimate how often requests overlap in Bazecor.

## What Bazecor checks before restore

**Bazecor can send settings before discovering a bad row.** For normal Defy backups the pinned [Settings importer](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/renderer/modules/Settings/BackupSettings.tsx#L118-L186) parses JSON, recognises an object with a backup property or an array with a first command, and checks keyboard family when product information exists. Broken JSON fails here. The [latest backup path](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/api/backup/Backup.ts#L570-L598) picks by file creation or change time and parses the file. It has no equivalent field validation.

[Restore](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/api/backup/Backup.ts#L361-L449) updates local neuron metadata for object backups before asking for help. It [filters unsupported names](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/api/backup/Backup.ts#L633-L671) when help succeeds, keeps unlisted brightness support and retains all names if help is unavailable. It adapts known palette and combo formats and moves Superkeys ahead of the keymap. It has no whole profile check for required settings, duplicate names, numeric ranges or complete tables. A read of help or the current combo format is distinct from a setter.

### Pinned method experiment

The offline experiment ran the TypeScript bodies from local commit `9ec3931` using the installed Node runtime with type stripping. It extracted Backup.ts lines 47 to 54, 361 to 449 and 608 to 671, the palette and combo helpers, Device.ts lines 281 to 335 and DeviceMap. Each case used a new mock Defy, an empty cache, a mock settings store and a recording request function. No Electron UI, real serial transport or private data was involved. The UI conclusions above come from source inspection. The 21 cases below passed objects with a `backup` property directly to `restoreBackup`.

| Synthetic input | Cases | Observed requests and result |
| --- | ---: | --- |
| Nonarray object or null element following brightness | 2 | Store and help ran, then an exception before any setter |
| Empty list or only an unsupported name with working help | 2 | Only the final mode setter ran after help, returned true |
| Missing data, serial error represented by an empty object, null, blank, boolean, nonnumeric text or 999 | 7 | Forwarded respectively as `undefined`, `[object Object]`, `null`, empty text, `1`, the text or `999`, returned true |
| Brightness 17 followed by a single 63 for each of six tables | 6 | Both requests and the final mode setter ran, returned true |
| Repeated brightness 17, 17, 19 | 1 | Cache suppressed the second 17, returned true |
| Failed help with an unlisted synthetic name | 1 | Attempted that name, returned true |
| Short keymap followed by short Superkeys | 1 | Sent Superkeys first, returned true |
| First setter request rejected by the mock transport | 1 | Device caught the error, the next setter and mode ran, returned true |

The [Embassy test](https://github.com/mbwilding/keyboard/blob/e65d60f/keyboards/dygma/defy/neuron-wireless/tests/usb/sockets/journal/profile.rs) separately sends brightness 17, a malformed row and `led.mode 0` to the Rust RAM model. All seven cold starts retained brightness. A lone 63 changed the first keymap, macro or Superkey field. The combo upload clamped the count to 32 and cleared every record. The single field palette and colour inputs and an object string for fade left those settings unchanged. The [release comparison](focus-storage.md#malformed-table-restores-in-qemu) tests these inputs separately in QEMU, including lines that consume a following command.

### Rust recovery validation

The [passive recovery check](../../tools/neuron-inspect/src/recovery.rs) previously accepted a nonempty Superkey table of any length. It now requires all 774 words in an ordinary export and shares [export validation](https://github.com/mbwilding/keyboard/blob/0bbc045/tools/neuron-inspect/src/recovery/replay/compare.rs) with the offline comparison. This covers recognised numeric commands, simulated live readback, cold restore and two modelled stock starts. Known legacy table conversions still apply. Explicit template replay permits short Superkey and macro prefixes. Missing optional commands remain possible in older exports. Pairing is excluded.

Use [offline replay](focus-storage.md#offline-export-replay) to check a file without opening USB. Even valid numeric fields can contain a misplaced reply. Compare independent captures where available. No check here changes Bazecor or makes its restore atomic.
