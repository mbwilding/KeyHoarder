#[cfg(any(test, not(feature = "left")))]
use nice_view::LAYOUT_BYTES;
use nice_view::Layout;
const CHUNK: usize = 57;
use settings_store::crc32;
use split_radio::{Rows, battery::Battery, link::Link};

const QUERY: u8 = 0;
const PREVIEW: u8 = 1;
const SAVE: u8 = 2;
const COMMIT: u8 = 3;
const UPDATE: usize = 26 + CHUNK;
const LAST: u8 = 128;

#[derive(Clone, Copy)]
struct Image {
    layout: Layout,
    crc: u32,
}

impl Image {
    fn new(layout: Layout) -> Self {
        Self {
            layout,
            crc: crc32(&layout.encode()),
        }
    }
}

#[cfg(any(test, feature = "left"))]
pub struct Request {
    bytes: [u8; 40 + UPDATE],
    next_chunk: usize,
    len: usize,
}

#[cfg(any(test, feature = "left"))]
impl Request {
    pub fn bytes(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

#[cfg(any(test, feature = "left"))]
pub struct Sender {
    live: Image,
    saved: Image,
    next: u32,
    pub status: (Option<u8>, bool),
    chunk: usize,
    pending: Option<([u8; 24], u32, u32)>,
}

#[cfg(any(test, feature = "left"))]
impl Sender {
    pub fn new(layout: Layout, now: u32) -> Self {
        let saved = Image::new(layout);
        Self {
            live: saved,
            saved,
            next: now,
            pending: None,
            chunk: 0,
            status: (None, false),
        }
    }

    pub fn change(&mut self, live: Layout, saved: Layout, now: u32) {
        if self.live.layout != live || self.saved.layout != saved {
            self.live = Image::new(live);
            self.saved = Image::new(saved);
            self.chunk = 0;
            self.status.1 = false;
            self.next = now;
        }
    }

    pub fn request(&mut self, link: &mut Link, now: u32) -> Option<Request> {
        if (now.wrapping_sub(self.next) as i32) < 0 {
            return None;
        }
        self.next = now.wrapping_add(300);
        let mut data = [QUERY; UPDATE];
        let mut len = 1;
        let mut next_chunk = 0;
        if let Some((nonce, active, stored)) = self.pending.take() {
            data[1..25].copy_from_slice(&nonce);
            let transfer = if stored != self.saved.crc {
                if active == self.saved.crc {
                    data[0] = COMMIT;
                    len = 25;
                    None
                } else {
                    Some((SAVE, &self.saved.layout))
                }
            } else if active != self.live.crc {
                Some((PREVIEW, &self.live.layout))
            } else {
                None
            };
            if let Some((op, layout)) = transfer {
                let bytes = layout.encode();
                let start = self.chunk * CHUNK;
                let end = (start + CHUNK).min(layout.wire_len());
                data[0] = op;
                data[25] = self.chunk as u8;
                if end == layout.wire_len() {
                    data[25] |= LAST;
                } else {
                    next_chunk = self.chunk + 1;
                }
                len = 26 + end - start;
                data[26..len].copy_from_slice(&bytes[start..end]);
            }
        }
        let mut request = Request {
            next_chunk,
            bytes: [0; 40 + UPDATE],
            len: 40 + len,
        };
        link.screen_request(&data[..len], &mut request.bytes[..40 + len]);
        Some(request)
    }

    pub fn read(
        &mut self,
        link: &Link,
        now: u32,
        request: &Request,
        reply: &[u8],
    ) -> Option<(Rows, Battery)> {
        let data = link.read_screen_reply(request.bytes(), reply)?;
        let active = u32::from_le_bytes(data[6..10].try_into().ok()?);
        let stored = u32::from_le_bytes(data[10..14].try_into().ok()?);
        self.chunk = request.next_chunk;
        self.pending = Some((reply[..24].try_into().ok()?, active, stored));
        self.status = (
            (data[14] <= 100).then_some(data[14]),
            stored == self.saved.crc && active == self.live.crc,
        );
        self.next = now.wrapping_add(if self.status.1 {
            if self.live.layout.enabled { 1000 } else { 5000 }
        } else if request.next_chunk != 0 || request.len == 41 {
            15
        } else {
            250
        });
        Some((
            data[..4].try_into().ok()?,
            Battery::decode([data[4], data[5]]),
        ))
    }
}

#[cfg(any(test, not(feature = "left")))]
pub struct Receiver {
    live: Image,
    saved: Image,
    challenge: Option<[u8; 24]>,
    buffer: [u8; LAYOUT_BYTES],
    received: usize,
    pending: Option<Image>,
}

#[cfg(any(test, not(feature = "left")))]
impl Receiver {
    pub fn new(layout: Layout) -> Self {
        let saved = Image::new(layout);
        Self {
            live: saved,
            saved,
            buffer: [0; LAYOUT_BYTES],
            received: 0,
            challenge: None,
            pending: None,
        }
    }

    pub fn layout(&self) -> Layout {
        self.live.layout
    }
    pub fn pending(&self) -> Option<Layout> {
        self.pending.map(|image| image.layout)
    }
    pub fn committed(&mut self) {
        if let Some(saved) = self.pending.take() {
            self.saved = saved;
        }
    }

    pub fn reply(
        &mut self,
        link: &mut Link,
        request: &[u8],
        rows: Rows,
        power: Battery,
        signal: Option<u8>,
    ) -> Option<[u8; 55]> {
        let mut buf = [0; UPDATE];
        let data = buf.get_mut(..request.len().checked_sub(40)?)?;
        link.read_screen_request(request, data)?;
        match data {
            [QUERY] => (),
            [op, rest @ ..]
                if rest.len() >= 24 && self.challenge.as_ref()?.as_slice() == &rest[..24] =>
            {
                let layout = match (*op, &rest[24..]) {
                    (COMMIT, []) => Some(self.live.layout),
                    (SAVE | PREVIEW, [part, bytes @ ..]) => {
                        let start = usize::from(*part & !LAST) * CHUNK;
                        if start != 0 && start != self.received {
                            return None;
                        }
                        let end = start + bytes.len();
                        self.buffer.get_mut(start..end)?.copy_from_slice(bytes);
                        if part & LAST != 0 {
                            self.received = 0;
                            Some(Layout::decode(&self.buffer[..end], true)?)
                        } else {
                            if bytes.len() != CHUNK || end >= LAYOUT_BYTES {
                                return None;
                            }
                            self.received = end;
                            None
                        }
                    }
                    _ => return None,
                };
                if let Some(layout) = layout {
                    self.live = Image::new(layout);
                    if *op != PREVIEW {
                        self.pending = (self.saved.layout != layout).then_some(self.live);
                    }
                }
            }
            _ => return None,
        }
        let mut payload = [0; 15];
        payload[14] = signal.unwrap_or(255);
        payload[..4].copy_from_slice(&rows);
        payload[4..6].copy_from_slice(&power.encode());
        payload[6..10].copy_from_slice(&self.live.crc.to_le_bytes());
        payload[10..14].copy_from_slice(&self.saved.crc.to_le_bytes());
        let reply = link.screen_reply(request, &payload);
        self.challenge = Some(reply[..24].try_into().ok()?);
        Some(reply)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nice_view::DisplayMode;

    const ORIGINAL: Layout = Layout::factory(true, DisplayMode::Dark);
    const OTHER: Layout = Layout::factory(true, DisplayMode::Light);

    struct Pair {
        left: Link,
        right: Link,
        tx: Sender,
        rx: Receiver,
    }
    impl Pair {
        fn new() -> Self {
            Self {
                left: Link::new(&[1; 32], [2; 16]),
                right: Link::new(&[1; 32], [3; 16]),
                tx: Sender::new(ORIGINAL, 0),
                rx: Receiver::new(ORIGINAL),
            }
        }

        fn exchange(&mut self, now: u32) -> usize {
            let q = self.tx.request(&mut self.left, now).unwrap();
            let rows = [1, 2, 4, 0];
            let power = Battery {
                mv: 3890,
                usb: false,
            };
            let r = self
                .rx
                .reply(&mut self.right, q.bytes(), rows, power, Some(82))
                .unwrap();
            assert_eq!(self.tx.read(&self.left, now, &q, &r), Some((rows, power)));
            q.len
        }
    }

    #[test]
    fn preview_then_save_uses_a_short_commit_and_waits_for_flash_verification() {
        let mut pair = Pair::new();
        assert_eq!(pair.exchange(0), 41);
        assert_eq!(pair.tx.status, (Some(82), true));
        assert!(pair.tx.request(&mut pair.left, 10).is_none());
        pair.tx.change(OTHER, ORIGINAL, 15);
        assert_eq!(pair.exchange(15), 66 + OTHER.wire_len());
        assert_eq!(pair.rx.layout(), OTHER);
        assert!(pair.rx.pending().is_none());
        pair.tx.change(OTHER, OTHER, 20);
        assert_eq!(pair.exchange(20), 65);
        assert_eq!(pair.rx.pending(), Some(OTHER));
        assert!(!pair.tx.status.1);
        pair.rx.committed();
        assert_eq!(pair.exchange(300), 65);
        assert!(pair.tx.status.1);
        assert_eq!(pair.exchange(1300), 41);
        assert!(pair.rx.pending().is_none());
    }

    #[test]
    fn artwork_is_assembled_before_switching_and_recovers_after_a_dropped_chunk() {
        let mut pair = Pair::new();
        let mut layout = OTHER;
        layout.widgets[3] = Some(nice_view::Kind::Picture.widget(5, 45, 3));
        layout.media = nice_view::Media::new(12, 12, &[10, 15]).unwrap();
        layout.media.set(149);
        pair.tx.change(layout, layout, 0);
        pair.exchange(0);
        pair.exchange(15);
        let _lost = pair.tx.request(&mut pair.left, 30).unwrap();
        assert_eq!(pair.exchange(330), 41);
        for i in 0..layout.wire_len().div_ceil(CHUNK) {
            assert_eq!(pair.rx.layout(), ORIGINAL);
            assert!(pair.rx.pending().is_none());
            assert!(pair.exchange(345 + 15 * i as u32) <= 125);
        }
        assert_eq!(pair.rx.layout(), layout);
        assert_eq!(pair.rx.pending(), Some(layout));
        pair.rx.committed();
        pair.exchange(800);
        assert!(pair.tx.status.1);
    }

    #[test]
    fn missed_save_survives_disconnect_and_reboot_and_recovers_without_wearing_flash() {
        let mut pair = Pair::new();
        pair.tx = Sender::new(OTHER, 0);
        pair.exchange(0);
        let q = pair.tx.request(&mut pair.left, 15).unwrap();
        let mut bad = q.bytes;
        bad[66] ^= 1;
        assert!(
            pair.rx
                .reply(&mut pair.right, &bad, [0; 4], Battery::default(), None)
                .is_none()
        );
        assert_eq!(pair.rx.layout(), ORIGINAL);
        assert_eq!(pair.exchange(315), 41);
        assert!(
            pair.rx
                .reply(&mut pair.right, q.bytes(), [0; 4], Battery::default(), None)
                .is_none()
        );
        assert_eq!(pair.exchange(330), 66 + OTHER.wire_len());
        let saved = pair.rx.pending().unwrap();
        assert_eq!(saved, OTHER);
        pair.rx = Receiver::new(saved);
        assert_eq!(pair.rx.layout(), OTHER);
        pair.tx = Sender::new(OTHER, 1000);
        assert_eq!(pair.exchange(1000), 41);
        assert!(pair.rx.pending().is_none());
    }
}
