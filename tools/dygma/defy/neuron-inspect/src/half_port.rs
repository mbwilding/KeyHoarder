use neuron_inspect::Result;
use serialport::{SerialPort, SerialPortType};
use std::{
    thread,
    time::{Duration, Instant},
};
pub fn wait(product: &str, timeout: Duration) -> Result<Box<dyn SerialPort>> {
    let board = keyboards::DYGMA_DEFY;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(45) {
        let mut ports = serialport::available_ports()?.into_iter().filter(|port| {
            let SerialPortType::UsbPort(usb) = &port.port_type else {
                return false;
            };
            usb.vid == board.usb_vendor
                && usb.pid == board.usb_product
                && usb.product.as_deref() == Some(product)
        });
        if let Some(port) = ports.next() {
            if ports.next().is_some() {
                return Err("Multiple matching Defy devices found".into());
            }
            match serialport::new(port.port_name, 115200)
                .timeout(timeout)
                .open()
            {
                Ok(port) => return Ok(port),
                Err(e)
                    if e.kind()
                        == serialport::ErrorKind::Io(std::io::ErrorKind::PermissionDenied) => {}
                Err(e) => return Err(e.into()),
            }
        }
        thread::sleep(Duration::from_millis(100));
    }
    Err("No matching Defy diagnostic found".into())
}
