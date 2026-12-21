extern crate std;

use crate::backup::{self, CHUNK, SIZE, protocol::*};
use std::{
    format,
    io::{self, Read, Write},
    vec,
    vec::Vec,
};

fn expect(port: &mut impl Read, expected: [u8; 8]) -> io::Result<()> {
    let mut reply = [0; 8];
    port.read_exact(&mut reply)?;
    if reply != expected {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Unexpected capture response",
        ));
    }
    Ok(())
}

pub fn receive(port: &mut (impl Read + Write), reference: &[u8]) -> io::Result<[Vec<u8>; 2]> {
    port.write_all(&HELLO)?;
    expect(port, READY)?;
    let mut captures = [vec![0; SIZE], vec![0; SIZE]];
    let result = (|| -> io::Result<()> {
        for (side, data) in captures.iter_mut().enumerate() {
            port.write_all(&START[side])?;
            let hand = ["Left", "Right"][side];
            expect(port, START[side]).map_err(|e| {
                io::Error::new(
                    e.kind(),
                    format!("{hand} loader did not confirm the stock layout ({e})"),
                )
            })?;
            for (index, chunk) in data.as_chunks_mut::<CHUNK>().0.iter_mut().enumerate() {
                let request = block(side, index);
                port.write_all(&request)
                    .and_then(|()| port.read_exact(chunk))
                    .and_then(|()| expect(port, request))
                    .map_err(|e| {
                        io::Error::new(e.kind(), format!("{hand} block {index} failed ({e})"))
                    })?;
            }
            backup::verify(data, reference).map_err(|e| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("{hand} capture failed verification ({e:?})"),
                )
            })?;
        }
        expect(port, END)
    })();
    let stop = port.write_all(&STOP);
    result?;
    stop?;
    Ok(captures)
}
