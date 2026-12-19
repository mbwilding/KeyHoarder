use dygma_neuron_wireless::vbus::SessionPower;

pub struct Power;
impl SessionPower for Power {
    fn begin_session(&self) -> bool {
        true
    }
    fn take_removal(&self) -> bool {
        false
    }
}

pub const fn line<const N: usize>(prefix: &[u8], field: &[u8]) -> [u8; N] {
    let mut buf = [0; N];
    let mut i = 0;
    while i < N - 1 {
        buf[i] = if i < prefix.len() {
            prefix[i]
        } else {
            field[(i - prefix.len()) % field.len()]
        };
        i += 1;
    }
    buf[N - 1] = b'\n';
    buf
}
