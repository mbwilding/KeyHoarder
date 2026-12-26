use crate::Result;
use dygma_device::defy::usb;
use serialport::{SerialPort, SerialPortInfo, SerialPortType};
use std::time::Duration;

fn check_port(path: &str, ports: &[SerialPortInfo], pid: u16) -> Result<()> {
    let mut matches = ports.iter().filter(|port| port.port_name == path);
    let port = matches.next().ok_or("serial port not found")?;
    if path.is_empty() || matches.next().is_some() {
        return Err("expected one explicitly named serial port".into());
    }
    match &port.port_type {
        SerialPortType::UsbPort(usb) if (usb.vid, usb.pid) == (usb::VENDOR, pid) => Ok(()),
        _ => Err(format!("expected Wireless Neuron USB 35ef:{pid:04x}").into()),
    }
}

pub fn open(path: &str) -> Result<Box<dyn SerialPort>> {
    open_pid(path, usb::LOADER)
}

pub fn application(path: &str) -> Result<Box<dyn SerialPort>> {
    open_pid(path, usb::APPLICATION)
}

fn open_pid(path: &str, pid: u16) -> Result<Box<dyn SerialPort>> {
    check_port(path, &serialport::available_ports()?, pid)?;
    let port = serialport::new(path, 115_200)
        .preserve_dtr_on_open()
        .timeout(Duration::from_secs(1))
        .open()?;
    check_port(path, &serialport::available_ports()?, pid)?;
    Ok(port)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serialport::UsbPortInfo;

    fn usb(vid: u16, pid: u16) -> SerialPortInfo {
        SerialPortInfo {
            port_name: "/dev/ttyACM0".into(),
            port_type: SerialPortType::UsbPort(UsbPortInfo {
                vid,
                pid,
                serial_number: None,
                manufacturer: None,
                product: None,
            }),
        }
    }

    #[test]
    fn requires_exact_bootloader_and_path() {
        let path = "/dev/ttyACM0";
        let boot = usb(0x35ef, 0x0013);
        let app = usb(0x35ef, 0x0012);
        assert!(check_port(path, std::slice::from_ref(&app), 0x0012).is_ok());
        assert!(check_port(path, std::slice::from_ref(&boot), 0x0012).is_err());
        assert!(check_port(path, std::slice::from_ref(&boot), 0x0013).is_ok());
        assert!(check_port("/dev/ttyACM1", std::slice::from_ref(&boot), 0x0013).is_err());
        assert!(check_port(path, std::slice::from_ref(&app), 0x0013).is_err());
        assert!(check_port(path, &[usb(0x1234, 0x0013)], 0x0013).is_err());
        assert!(check_port(path, &[boot, app], 0x0013).is_err());
        assert!(check_port(path, &[], 0x0013).is_err());
    }
}
