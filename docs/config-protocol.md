# Configuration protocol

The Rust firmware is configured over a vendor HID interface instead of Focus. Browsers reach it through WebHID and desktop tools through hidapi, with no drivers. Focus over CDC still works during the migration and shares the same model.

## Interface

The firmware adds interface 3 to the composite device: HID with no subclass, usage page `0xFF60`, usage `0x61`. It has 64 byte input and output reports without report IDs, carried on interrupt endpoints `0x84` IN and `0x02` OUT at 1 ms. Configuration traffic therefore never shares an endpoint with keyboard, mouse or Layer Lens reports on `0x83`. The [descriptor test](../keyboards/dygma/defy/neuron-wireless/tests/usb/main.rs) checks the full configuration descriptor and the new report descriptor byte for byte.

## Frames and messages

The [`config-protocol`](../crates/config-protocol/src/lib.rs) crate is shared by the firmware and every client. Each report is one frame. Its header holds flags (first, last, event), a 16 bit request ID, a sequence number and the payload length, followed by up to 59 payload bytes. A message is a postcard encoding of a request, response or event, split across frames. Messages are limited to 512 bytes and table slices to 448 bytes. A frame out of sequence, from another request or past the limit drops the partial message, and the next first frame starts cleanly.

| Request | Reply |
| --- | --- |
| `Describe` | Protocol version, firmware version, keyboard, rows, columns, layer limit, scalar count, table lengths and the layer name length |
| `ReadTable`, `WriteTable` | Slices of keys, Superkeys, combos, macros, palette or colours. Word tables are little endian and must be word aligned |
| `ScalarInfo`, `ReadScalar`, `WriteScalar` | Name, range and value of each scalar setting. Writes outside the range are rejected rather than clamped |
| `ReadLayerName`, `WriteLayerName` | Up to 24 bytes of UTF-8 per layer |
| `ReadMode`, `WriteMode` | LED mode, 0 to 10 |
| `Layers`, `MoveToLayer` | Displayed layer and active mask, or a move |
| `Save`, `SaveStatus` | The settings store state; a save replies once it has verified or failed |
| `Loader(Status \| Arm \| Confirm)` | N2 entry; in key confirmed builds, arm, press the top left key, then confirm |

Events are frames with the event flag and ID 0. The firmware pushes layer changes and other Layer Lens events from the key engine, with a bounded queue of eight that drops the oldest.

## Firmware

The [handler](../crates/usb-composite/src/config.rs) runs in the same loop as the CDC Focus channel. That loop waits on Focus bytes, configuration frames and queued events at once, so a single task owns the model. Each request goes through the typed `Model` setters and the same post-processing as a Focus line: keyscan interval, alias rebuild, engine update, then any save or loader entry. Saves and loader entry happen after the reply, as with Focus.

Adding the interface cost about 8 KiB of flash and 2.5 KiB of static RAM, and the replay stack peak rose by 488 bytes. In the journal replays, peak waits rose by up to 56 guest instructions and totals by about 2.7 percent. Poll counts and peak positions were unchanged. Installer and rollback interruption counts rose because the image spans more pages. Every parallel suite passed on 20 December 2026.

## Tests

- **Protocol crate.** Frames split and reassemble at every boundary length. Bad sequences, foreign IDs and overflow are rejected and the assembler recovers. Every request and response round trips through postcard.
- **USB sessions.** The [`usb-sim` sessions](../keyboards/dygma/defy/neuron-wireless/tests/usb/config.rs) cover:
  - describe, and key and macro tables written over HID and read back over both HID and Focus;
  - scalar ranges and layer names shared with Focus;
  - malformed, misaligned and oversized requests;
  - a layer move with its pushed event;
  - save and loader replies on a host build without storage or a loader.
