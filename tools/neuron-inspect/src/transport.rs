use crate::Result;
use serialport::{SerialPort, SerialPortInfo, SerialPortType};
use std::time::Duration;

fn check_port(path: &str, ports: &[SerialPortInfo]) -> Result<()> {
    let mut matches = ports.iter().filter(|port| port.port_name == path);
    let port = matches.next().ok_or("serial port not found")?;
    if path.is_empty() || matches.next().is_some() {
        return Err("expected one explicitly named serial port".into());
    }
    match &port.port_type {
        SerialPortType::UsbPort(usb) if (usb.vid, usb.pid) == (0x35ef, 0x0013) => Ok(()),
        _ => Err("expected Wireless Neuron bootloader USB 35ef:0013".into()),
    }
}

pub fn open(path: &str) -> Result<Box<dyn SerialPort>> {
    check_port(path, &serialport::available_ports()?)?;
    let port = serialport::new(path, 115_200)
        .preserve_dtr_on_open()
        .timeout(Duration::from_secs(1))
        .open()?;
    check_port(path, &serialport::available_ports()?)?;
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
        assert!(check_port(path, std::slice::from_ref(&boot)).is_ok());
        assert!(check_port("/dev/ttyACM1", std::slice::from_ref(&boot)).is_err());
        assert!(check_port(path, std::slice::from_ref(&app)).is_err());
        assert!(check_port(path, &[usb(0x1234, 0x0013)]).is_err());
        assert!(check_port(path, &[boot, app]).is_err());
        assert!(check_port(path, &[]).is_err());
    }
}
