use defy_half_loader::{
    Error,
    backup::{CHUNK, Request, SIZE, StockReader, Transport, verify},
    survey::{self, Fault, Operation},
};
use dygma_protocol::Side;

struct Reader<'a> {
    address: u8,
    data: &'a [u8],
    count: usize,
    timeout: Option<usize>,
    mismatch: bool,
}

impl<'a> Reader<'a> {
    fn new(address: u8, data: &'a [u8]) -> Self {
        Self {
            address,
            data,
            count: 0,
            timeout: None,
            mismatch: false,
        }
    }
}

impl survey::Transport for Reader<'_> {
    fn transact(&mut self, address: u8, op: Operation<'_>) -> Result<(), Fault> {
        assert_eq!(address, self.address);
        match op {
            Operation::ReadInfo(out) => {
                let mut info = [
                    0x4b534352u32,
                    1,
                    1,
                    0x01000000,
                    0x5000,
                    0x5000,
                    0x5100,
                    0x1fb000,
                    4096,
                    256,
                    1024,
                ];
                if self.mismatch {
                    info[3] ^= 1;
                }
                for (dst, value) in out.as_chunks_mut::<4>().0.iter_mut().zip(info) {
                    dst.copy_from_slice(&value.to_le_bytes());
                }
            }
            Operation::ReadSeal(out) => out.copy_from_slice(&self.data[..28]),
            _ => assert!(matches!(
                op.command().unwrap(),
                b"B" | b"I" | b"R" | [0, 80, 0, 0, 28, 0, 0, 0]
            )),
        }
        Ok(())
    }
}

impl Transport for Reader<'_> {
    fn read_block(&mut self, request: Request, out: &mut [u8; CHUNK]) -> Result<(), Fault> {
        assert_eq!(request.address(), self.address);
        let offset = self.count * 256;
        let region = request.region();
        assert_eq!(region[..4], (0x5000 + offset as u32).to_le_bytes());
        assert_eq!(region[4..], 256u32.to_le_bytes());
        self.count += 1;
        if self.timeout == Some(offset) {
            return Err(Fault::Timeout);
        }
        out.copy_from_slice(&self.data[offset..offset + 256]);
        Ok(())
    }
}

fn fixture() -> Vec<u8> {
    let mut data = vec![0; SIZE];
    for (dst, word) in data[..28]
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip([1u32, 28, 0xac961a9c, 0x6000, 216804, 0x16736873, 0x01000000])
    {
        dst.copy_from_slice(&word.to_le_bytes());
    }
    data[SIZE - CHUNK..].fill(0xff);
    data
}

#[test]
fn mismatch_or_timeout_stops_before_any_further_reads() {
    let mut bytes = fixture();
    let mut bus = Reader::new(0x5a, &bytes);
    bus.mismatch = true;
    assert!(matches!(
        StockReader::open(&mut bus, Side::Left),
        Err(Fault::Layout)
    ));
    assert_eq!(bus.count, 0);
    bytes[8] ^= 1;
    let mut bus = Reader::new(0x5a, &bytes);
    assert!(matches!(
        StockReader::open(&mut bus, Side::Left),
        Err(Fault::Layout)
    ));
    assert_eq!(bus.count, 0);
    bytes[8] ^= 1;
    let mut out = [0; CHUNK];
    for offset in [0, CHUNK, SIZE - CHUNK] {
        let mut bus = Reader::new(0x5a, &bytes);
        bus.timeout = Some(offset);
        let mut reader = StockReader::open(&mut bus, Side::Left).unwrap();
        for i in (0..offset).step_by(CHUNK) {
            assert_eq!(reader.read_next(&mut out), Ok(Some(i)));
        }
        assert_eq!(reader.read_next(&mut out), Err(Fault::Timeout));
        assert_eq!(reader.read_next(&mut out), Err(Fault::Timeout));
        assert_eq!(bus.count, offset / CHUNK + 1);
    }
    assert!(matches!(
        verify(&bytes, &bytes[..SIZE - CHUNK]),
        Err(Error::Image)
    ));
}

#[test]
#[ignore = "requires stock Defy 2.6.0"]
fn capture_the_release_over_both_read_only_addresses() {
    let reference =
        std::fs::read("../../official/Firmware-release/Defy/Wireless Neuron/2.6.0/keyscanner.bin")
            .unwrap();
    let mut flash = reference.clone();
    flash.resize(SIZE, 0xff);
    for (side, addr) in [(Side::Left, 0x5a), (Side::Right, 0x5b)] {
        let mut bus = Reader::new(addr, &flash);
        let mut reader = StockReader::open(&mut bus, side).unwrap();
        let mut out = [0; CHUNK];
        let mut capture = Vec::new();
        while let Some(offset) = reader.read_next(&mut out).unwrap() {
            assert_eq!(offset, capture.len());
            capture.extend_from_slice(&out);
        }
        assert_eq!(reader.read_next(&mut out), Ok(None));
        assert_eq!(bus.count, 864);
        verify(&capture, &reference).unwrap();
        assert!(verify(&capture[..SIZE - 1], &reference).is_err());
        for at in [
            0,
            28,
            4096,
            4356,
            reference.len() - 1,
            reference.len(),
            SIZE - 1,
        ] {
            capture[at] ^= 1;
            assert!(verify(&capture, &reference).is_err());
            capture[at] ^= 1;
        }
    }
}
