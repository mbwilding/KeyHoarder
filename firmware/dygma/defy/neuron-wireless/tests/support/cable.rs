use defy_half::Spi;
use dygma_neuron_wireless::bridge::Bridge;
use dygma_protocol::{Error, spi::MAX_TRANSFER};
use dygma_split_link::wired::Port;

pub struct Cable<'a>(pub Option<&'a Bridge<'a>>, pub Port, pub u32);

impl Spi for Cable<'_> {
    fn exchange(&mut self, bytes: &mut [u8]) -> Result<(), Error> {
        let bridge = self.0.ok_or(Error::Truncated)?;
        let mut tx = [255; MAX_TRANSFER];
        let n = bridge.response(self.1, &mut tx);
        assert!(n <= bytes.len());
        bridge.transfer(self.1, self.2, bytes)?;
        bytes.copy_from_slice(&tx[..bytes.len()]);
        Ok(())
    }
}
