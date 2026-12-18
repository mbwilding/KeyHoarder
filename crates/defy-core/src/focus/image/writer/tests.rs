use super::*;
use crate::focus::image::{BRIGHTNESS, restore, save, tests::send};

struct Rig {
    writer: Writer,
    pages: [u8; SIZE],
    now: u32,
}

impl Rig {
    fn new() -> Self {
        let mut pages = [0xff; SIZE];
        pages[5] = 7;
        pages[SIZE - 1] = 9;
        save(&mut Focus::default(), &mut pages).unwrap();
        Self {
            writer: Writer::open(&pages).unwrap(),
            pages,
            now: u32::MAX - 200,
        }
    }

    fn edit(&mut self) {
        send(&mut self.writer.focus, "led.brightness 17");
        self.writer.request_reset();
    }

    fn advance(&mut self, ms: u32) {
        self.now = self.now.wrapping_add(ms);
    }

    fn finish(&mut self, ticket: u64, result: Completion) {
        assert!(self.writer.complete(self.now, ticket, result));
        assert!(!self.writer.complete(self.now, ticket, result));
    }

    fn erase_request(&mut self) -> u64 {
        for _ in 0..160 {
            match self.writer.poll(self.now, &self.pages) {
                Step::Progress => (),
                Step::Erase { ticket } => return ticket,
                step => panic!("{step:?}"),
            }
        }
        panic!("erase missing");
    }

    fn backoff(&mut self) {
        for _ in 0..40 {
            match self.writer.poll(self.now, &self.pages) {
                Step::Progress => (),
                Step::Wait(RETRY_MS) => {
                    self.advance(RETRY_MS - 1);
                    assert_eq!(self.writer.poll(self.now, &self.pages), Step::Wait(1));
                    self.advance(1);
                    return;
                }
                step => panic!("{step:?}"),
            }
        }
        panic!("retry missing");
    }
}

#[test]
fn unchanged_alias_rewrite_does_not_erase_the_rust_snapshot() {
    let mut rig = Rig::new();
    let command = "superkeys.map 4 224 1 1 1 1";
    send(&mut rig.writer.focus, command);
    send(&mut rig.writer.focus, "keymap.custom 53980");
    save(&mut rig.writer.focus, &mut rig.pages).unwrap();
    rig.writer = Writer::open(&rig.pages).unwrap();
    send(&mut rig.writer.focus, command);
    assert_eq!(rig.writer.poll(rig.now, &rig.pages), Step::Wait(1001));
    rig.advance(1001);
    for _ in 0..200 {
        match rig.writer.poll(rig.now, &rig.pages) {
            Step::Progress => (),
            Step::Idle => return,
            step => panic!("{step:?}"),
        }
    }
    panic!("unchanged role still pending");
}

#[test]
fn unchanged_image_skips_erase_even_after_timer_wrap() {
    let mut rig = Rig::new();
    send(&mut rig.writer.focus, "led.brightness 17");
    assert_eq!(rig.writer.poll(rig.now, &rig.pages), Step::Wait(1001));
    rig.advance(900);
    assert_eq!(rig.pages[BRIGHTNESS], 255);
    send(&mut rig.writer.focus, "led.brightness 255");
    assert_eq!(rig.writer.poll(rig.now, &rig.pages), Step::Wait(1001));
    rig.advance(1000);
    assert_eq!(rig.writer.poll(rig.now, &rig.pages), Step::Wait(1));
    rig.advance(1);
    for _ in 0..160 {
        match rig.writer.poll(rig.now, &rig.pages) {
            Step::Progress => (),
            Step::Idle => return,
            step => panic!("{step:?}"),
        }
    }
    panic!("unchanged image still pending");
}

#[test]
fn edits_before_every_preparation_boundary_replace_the_unsubmitted_snapshot() {
    let mut boundaries = 0;
    let mut probe = Rig::new();
    probe.edit();
    while probe.writer.poll(probe.now, &probe.pages) == Step::Progress {
        boundaries += 1;
        assert!(boundaries < 160);
    }
    assert!(boundaries > SIZE / CHUNK);
    for cut in 1..=boundaries {
        let mut rig = Rig::new();
        rig.edit();
        for _ in 0..cut {
            assert_eq!(rig.writer.poll(rig.now, &rig.pages), Step::Progress);
        }
        for cmd in [
            "led.brightness 30",
            "keymap.custom 53980 5",
            "superkeys.map 4 224 1 1 1 1",
            "palette 1 2 3 4",
            "colormap.map 1 2",
            "macros.map 3 4 0",
        ] {
            send(&mut rig.writer.focus, cmd);
            assert_eq!(rig.writer.poll(rig.now, &rig.pages), Step::Progress);
        }
        rig.erase_request();
        let mut boot = restore(&rig.writer.save.transfer.snapshot).unwrap();
        assert_eq!(send(&mut boot, "led.brightness"), b"30 \r\n.\r\n");
        assert!(send(&mut boot, "keymap.custom").starts_with(b"53980 5 "));
        assert!(send(&mut boot, "superkeys.map").starts_with(b"4 224 "));
        assert!(send(&mut boot, "palette").starts_with(b"1 2 3 4 "));
        assert!(send(&mut boot, "colormap.map").starts_with(b"1 2 "));
        assert!(send(&mut boot, "macros.map").starts_with(b"3 4 0 "));
    }
}

#[test]
fn every_programmed_word_before_the_header_is_unbootable() {
    let mut rig = Rig::new();
    rig.edit();
    let mut written = 0;
    for _ in 0..300 {
        match rig.writer.poll(rig.now, &rig.pages) {
            Step::Progress => (),
            Step::Erase { ticket } => {
                rig.pages.fill(0xff);
                rig.finish(ticket, Completion::Success);
            }
            Step::Program {
                ticket,
                offset,
                bytes,
            } => {
                assert!(bytes.len() <= CHUNK);
                assert_eq!(offset, (written + HEADER) % SIZE);
                for (i, word) in bytes.as_chunks::<4>().0.iter().enumerate() {
                    assert!(restore(&rig.pages).is_err());
                    let start = offset + i * 4;
                    rig.pages[start..start + 4].copy_from_slice(word);
                    written += 4;
                }
                rig.finish(ticket, Completion::Success);
            }
            Step::ResetReady => {
                assert_eq!(written, SIZE);
                let mut boot = restore(&rig.pages).unwrap();
                assert_eq!(send(&mut boot, "led.brightness"), b"17 \r\n.\r\n");
                assert_eq!([rig.pages[5], rig.pages[SIZE - 1]], [7, 9]);
                return;
            }
            step => panic!("{step:?}"),
        }
    }
    panic!("reset still pending");
}

#[test]
fn rejection_and_failed_callbacks_exhaust_the_budget_without_programming() {
    for (result, reason) in [
        (Completion::Rejected, Failure::Rejected),
        (Completion::Failed, Failure::Callback),
    ] {
        let mut rig = Rig::new();
        rig.edit();
        for attempt in 1..=ATTEMPTS {
            let ticket = rig.erase_request();
            assert!(
                !rig.writer
                    .complete(rig.now, ticket - 1, Completion::Success)
            );
            rig.finish(ticket, result);
            if attempt < ATTEMPTS {
                rig.backoff();
            }
        }
        rig.advance(10000);
        assert_eq!(rig.writer.poll(rig.now, &rig.pages), Step::Fault(reason));
    }
}

#[test]
fn timeout_blocks_reset_and_discards_late_success_in_either_order() {
    for callback_first in [false, true] {
        let mut rig = Rig::new();
        rig.edit();
        let ticket = rig.erase_request();
        rig.advance(TIMEOUT_MS - 1);
        assert_eq!(rig.writer.poll(rig.now, &rig.pages), Step::Wait(1));
        rig.advance(1);
        if !callback_first {
            assert_eq!(
                rig.writer.poll(rig.now, &rig.pages),
                Step::Fault(Failure::Timeout)
            );
        }
        assert!(!rig.writer.complete(rig.now, ticket, Completion::Success));
        assert_eq!(
            rig.writer.poll(rig.now, &rig.pages),
            Step::Fault(Failure::Timeout)
        );
    }
}

#[test]
fn failed_readback_blocks_program_or_reset_at_each_phase() {
    for stage in [Check::Erased, Check::Body, Check::Final] {
        let mut rig = Rig::new();
        rig.edit();
        let mut erases = 0;
        let mut headers = 0;
        for _ in 0..800 {
            match rig.writer.poll(rig.now, &rig.pages) {
                Step::Progress => (),
                Step::Wait(RETRY_MS) => rig.advance(RETRY_MS),
                Step::Erase { ticket } => {
                    erases += 1;
                    rig.pages.fill(0xff);
                    if matches!(stage, Check::Erased) {
                        rig.pages[SIZE - 1] = 0;
                    }
                    rig.finish(ticket, Completion::Success);
                }
                Step::Program {
                    ticket,
                    offset,
                    bytes,
                } => {
                    assert!(!matches!(stage, Check::Erased));
                    rig.pages[offset..offset + bytes.len()].copy_from_slice(bytes);
                    if offset == 0 {
                        headers += 1;
                        rig.pages[SIZE - 1] ^= 1;
                    } else if matches!(stage, Check::Body) && offset == HEADER {
                        rig.pages[HEADER] ^= 1;
                    }
                    rig.finish(ticket, Completion::Success);
                }
                Step::Fault(reason) => {
                    assert_eq!(
                        reason,
                        if matches!(stage, Check::Erased) {
                            Failure::EraseMismatch
                        } else {
                            Failure::WriteMismatch
                        }
                    );
                    assert_eq!(erases, ATTEMPTS);
                    assert_eq!(
                        headers,
                        if matches!(stage, Check::Final) {
                            ATTEMPTS
                        } else {
                            0
                        }
                    );
                    break;
                }
                step => panic!("{step:?}"),
            }
        }
        assert!(matches!(
            rig.writer.poll(rig.now, &rig.pages),
            Step::Fault(_)
        ));
    }
}

#[test]
fn edits_during_every_request_survive_retry_and_delay_reset_until_verified() {
    const REQUESTS: usize = 2 + SIZE / CHUNK;
    for interrupt in 1..=REQUESTS {
        for result in [
            Completion::Success,
            Completion::Rejected,
            Completion::Failed,
        ] {
            let mut rig = Rig::new();
            send(&mut rig.writer.focus, "led.brightness 17");
            assert_eq!(rig.writer.poll(rig.now, &rig.pages), Step::Wait(1001));
            rig.advance(1001);
            let mut request = 0;
            let mut saved = 0;
            for _ in 0..800 {
                let (ticket, offset, data) = match rig.writer.poll(rig.now, &rig.pages) {
                    Step::Progress => continue,
                    Step::Wait(RETRY_MS) => {
                        rig.advance(RETRY_MS);
                        continue;
                    }
                    Step::Erase { ticket } => (ticket, None, &[][..]),
                    Step::Program {
                        ticket,
                        offset,
                        bytes,
                    } => (ticket, Some(offset), bytes),
                    Step::ResetReady => break,
                    step => panic!("{step:?}"),
                };
                request += 1;
                let outcome = if request == interrupt {
                    result
                } else {
                    Completion::Success
                };
                if outcome != Completion::Rejected {
                    if let Some(start) = offset {
                        for (byte, source) in
                            rig.pages[start..start + data.len()].iter_mut().zip(data)
                        {
                            *byte &= source;
                        }
                        if start == 0 && outcome == Completion::Success {
                            assert_eq!(rig.pages[BRIGHTNESS], if saved == 0 { 17 } else { 33 });
                            saved += 1;
                        }
                    } else {
                        rig.pages.fill(0xff);
                    }
                }
                if request == interrupt {
                    send(&mut rig.writer.focus, "led.brightness 33");
                    rig.writer.request_reset();
                    assert_eq!(rig.writer.poll(rig.now, &rig.pages), Step::Wait(TIMEOUT_MS));
                }
                rig.advance(1);
                rig.finish(ticket, outcome);
            }
            assert_eq!(saved, 2);
            assert_eq!(rig.writer.poll(rig.now, &rig.pages), Step::ResetReady);
            let mut boot = restore(&rig.pages).unwrap();
            assert_eq!(send(&mut boot, "led.brightness"), b"33 \r\n.\r\n");
        }
    }
}

#[test]
fn torn_header_can_select_another_valid_layer_or_custom_mode() {
    let mut pages = Rig::new().pages;
    assert_eq!(pages[0], 0);
    let mut alternatives = 0;
    for flags in 1..=u8::MAX {
        pages[0] = flags;
        let layer = flags & 127;
        let custom = flags >= 128;
        let accepted = layer >= 126 || layer < if custom { 10 } else { 12 };
        let result = Writer::open(&pages);
        assert_eq!(result.is_ok(), accepted);
        if let Ok(writer) = result {
            assert_eq!(writer.focus.only_custom, custom);
            assert_eq!(writer.focus.default_layer, u16::from(layer));
            alternatives += 1;
        }
    }
    assert_eq!(alternatives, 25);
    pages[0] = 0;
    for byte in 1..HEADER {
        let original = pages[byte];
        for value in 0..=u8::MAX {
            pages[byte] = value;
            assert_eq!(Writer::open(&pages).is_ok(), value == original);
        }
        pages[byte] = original;
    }
}

#[test]
fn interrupted_erase_can_silently_change_the_macro_table() {
    use crate::focus::image::{COMBOS, MACROS};
    let mut pages = Rig::new().pages;
    pages[MACROS..COMBOS].fill(7);
    let before = pages;
    for cut in (MACROS.next_multiple_of(4)..=COMBOS - 4).step_by(4) {
        pages[cut..cut + 4].fill(0xff);
        let writer = Writer::open(&pages).unwrap();
        assert_eq!(writer.focus.settings.macros, pages[MACROS..COMBOS]);
        assert_ne!(writer.focus.settings.macros, before[MACROS..COMBOS]);
    }
    for page in 0..2 {
        pages = before;
        pages[page * 4096..(page + 1) * 4096].fill(0xff);
        assert!(Writer::open(&pages).is_err());
    }
}

#[test]
fn verification_detects_a_changed_byte_at_every_offset_in_each_phase() {
    let mut rig = Rig::new();
    let transfer = &mut rig.writer.save.transfer;
    for check in [Check::Unchanged, Check::Erased, Check::Body, Check::Final] {
        rig.pages = transfer.snapshot;
        match check {
            Check::Erased => rig.pages.fill(255),
            Check::Body => rig.pages[..HEADER].fill(255),
            _ => {}
        }
        for index in 0..SIZE {
            let offset = index / CHUNK * CHUNK;
            transfer.phase = Phase::Check(check, offset);
            rig.pages[index] ^= 1 << (index % 8);
            transfer.check(rig.now, &rig.pages, check, offset);
            assert!(
                match check {
                    Check::Unchanged => matches!(transfer.phase, Phase::Erase),
                    _ => matches!(transfer.phase, Phase::Retry(_)),
                },
                "byte {index}"
            );
            rig.pages[index] ^= 1 << (index % 8);
        }
    }
}

#[test]
fn reserved_storage_rejects_partial_loads_and_never_reopens_a_live_writer() {
    let mut rig = Rig::new();
    let mut slot = WriterStorage::default();
    let mut damaged = rig.pages;
    damaged[BRIGHTNESS + 4] = 1;
    assert_eq!(
        slot.open(&damaged).err(),
        Some(Error::Field("led.brightness"))
    );
    assert!(slot.parser.is_none() && slot.save.is_none());
    let (parser, pending) = slot.open(&rig.pages).unwrap();
    assert_eq!(pending.transfer.snapshot, rig.pages);
    assert_eq!(
        send(parser, "led.brightness"),
        send(&mut rig.writer.focus, "led.brightness")
    );
    send(parser, "led.brightness 17");
    pending.request_reset();
    assert_eq!(pending.poll(parser, 0, &rig.pages), Step::Progress);
    assert_eq!(slot.open(&damaged).err(), Some(Error::AlreadyOpen));
    assert_eq!(
        send(slot.parser.as_mut().unwrap(), "led.brightness"),
        b"17 \r\n.\r\n"
    );
    assert!(slot.save.as_ref().unwrap().reset);
}

#[test]
fn reserved_storage_matches_owned_writer_through_verification() {
    let mut rig = Rig::new();
    let mut slot = WriterStorage::default();
    let (parser, pending) = slot.open(&rig.pages).unwrap();
    for command in [
        "keymap.custom 53980 4 5 6",
        "superkeys.map 4 224 1 1 1 1",
        "macros.map 8 4 0",
    ] {
        assert_eq!(send(parser, command), send(&mut rig.writer.focus, command));
    }
    rig.writer.request_reset();
    pending.request_reset();
    for now in 0..512 {
        let next = pending.poll(parser, now, &rig.pages);
        assert_eq!(next, rig.writer.poll(now, &rig.pages));
        let ticket = match next {
            Step::Progress => continue,
            Step::Erase { ticket } => {
                rig.pages.fill(255);
                ticket
            }
            Step::Program {
                ticket,
                offset,
                bytes,
            } => {
                rig.pages[offset..offset + bytes.len()].copy_from_slice(bytes);
                ticket
            }
            Step::ResetReady => {
                assert_eq!(rig.pages[5], 7);
                assert_eq!(rig.pages[SIZE - 1], 9);
                let mut boot = restore(&rig.pages).unwrap();
                assert!(send(&mut boot, "macros.map").starts_with(b"8 4 0 "));
                return;
            }
            _ => panic!("unexpected save state"),
        };
        assert!(rig.writer.complete(now, ticket, Completion::Success));
        assert!(pending.complete(now, ticket, Completion::Success));
    }
    panic!("save did not finish");
}

#[test]
fn unchanged_forced_save_does_not_accelerate_a_later_edit() {
    use crate::focus::image::ble::{self, Edit};
    let mut rig = Rig::new();
    ble::replay(&mut rig.pages).unwrap();
    rig.writer = Writer::open(&rig.pages).unwrap();
    rig.writer.save.edit_ble(Edit::Channel(0), rig.now).unwrap();
    rig.writer.save.request_flush();
    for _ in 0..160 {
        assert_eq!(rig.writer.poll(rig.now, &rig.pages), Step::Progress);
        if rig.writer.save.finished() {
            rig.writer
                .save
                .edit_ble(Edit::Force(true), rig.now)
                .unwrap();
            assert_eq!(rig.writer.poll(rig.now, &rig.pages), Step::Wait(1001));
            return;
        }
    }
    panic!("unchanged save never finished");
}

#[test]
fn invalid_ble_edits_do_not_start_or_cancel_saves() {
    use crate::focus::image::ble::{CHANNEL, Edit, Error, FORCE, NAME};
    for (offset, value, error) in [
        (CHANNEL, 5, Error::Channel),
        (FORCE, 2, Error::ForceFlag),
        (NAME, 1, Error::UnterminatedName),
    ] {
        let mut rig = Rig::new();
        rig.pages[CHANNEL..=FORCE].fill(0);
        rig.pages[NAME..CHANNEL].fill(0);
        if offset == NAME {
            rig.pages[NAME..CHANNEL].fill(value);
        } else {
            rig.pages[offset] = value;
        }
        rig.writer = Writer::open(&rig.pages).unwrap();
        assert_eq!(
            rig.writer.save.edit_ble(Edit::Force(true), rig.now),
            Err(error)
        );
        assert_eq!(rig.writer.poll(rig.now, &rig.pages), Step::Idle);
        assert!(rig.writer.save.transfer.snapshot == rig.pages);
    }
    let mut rig = Rig::new();
    rig.writer.save.edit_ble(Edit::Channel(3), rig.now).unwrap();
    rig.advance(1000);
    for id in 5..=255 {
        assert_eq!(
            rig.writer.save.edit_ble(Edit::Channel(id), rig.now),
            Err(Error::Channel)
        );
    }
    assert_eq!(rig.writer.poll(rig.now, &rig.pages), Step::Wait(1));
    rig.advance(1);
    rig.erase_request();
    assert_eq!(rig.writer.save.transfer.snapshot[CHANNEL], 3);
}
