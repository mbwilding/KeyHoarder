extern crate std;

use super::*;
use std::{
    io::{self, Read, Write},
    vec,
};

pub struct Plan<'a> {
    stock: &'a [u8; backup::SIZE],
    side: Side,
    mode: Mode,
    window: [u8; WINDOW],
}

impl<'a> Plan<'a> {
    pub fn new(
        side: Side,
        stock: &'a [u8],
        mode: Mode,
        keys: Option<&[u8]>,
    ) -> Result<Self, &'static str> {
        let stock: &[u8; backup::SIZE] =
            stock.try_into().map_err(|_| "Wrong stock backup length")?;
        if Sha256::digest(&stock[..WINDOW])[..] != STOCK
            || Sha256::digest(&stock[WINDOW..])[..] != SUFFIX
        {
            return Err("Expected the verified 2.6.0 scanner backup with erased tail");
        }
        let mut window = [255; WINDOW];
        match (mode, keys) {
            (
                Mode::Keys | Mode::Previous | Mode::KeyLeds | Mode::Underglow | Mode::Bright,
                Some(bytes),
            ) if bytes.len() == mode.len_bytes() => {
                window[..bytes.len()].copy_from_slice(bytes);
                if !mode.accepts(&window) {
                    return Err("Unknown scanner image");
                }
            }
            (Mode::Stock | Mode::Check, None) => window.copy_from_slice(&stock[..WINDOW]),
            _ => return Err("Incorrect image for this operation"),
        }
        Ok(Self {
            side,
            stock,
            mode,
            window,
        })
    }

    pub fn side(&self) -> Side {
        self.side
    }

    pub fn run(&self, port: &mut (impl Read + Write)) -> io::Result<Mode> {
        self.transfer(port, false, false)
    }

    fn transfer(
        &self,
        port: &mut (impl Read + Write),
        update: bool,
        install: bool,
    ) -> io::Result<Mode> {
        let side = self.side;
        let mode = self.mode;
        let mut data = vec![0; backup::SIZE];
        port.write_all(&hello(side))?;
        let mut response = [0; 8];
        port.read_exact(&mut response)?;
        let window_check = update && response == tag(side, WINDOW_CHECK);
        if !window_check && response != ready(side) {
            return Err(io::Error::other("Unexpected scanner recovery response"));
        }
        port.write_all(&mode.request(side))?;
        expect(port, mode.request(side))?;
        if mode != Mode::Check {
            port.write_all(&self.window)?;
        }
        port.read_exact(&mut data[..WINDOW])?;
        let current = update && data[..WINDOW] == self.window;
        let skip = current && window_check;
        if !skip {
            port.read_exact(&mut data[WINDOW..])?;
            if data[WINDOW..] != self.stock[WINDOW..] {
                return Err(io::Error::other(
                    "Outside the trial area stock differs. No write requested",
                ));
            }
        }
        expect(port, tag(side, BEFORE))?;
        let hash = Sha256::digest(&data[..WINDOW]).into();
        let installed = Mode::installed(hash);
        if mode == Mode::Check && installed.is_none() {
            return Err(io::Error::other("Unrecognised scanner. No write requested"));
        }
        if mode != Mode::Check && !current && !mode.can_replace(side, hash) {
            return Err(io::Error::other(
                "Unknown or identical scanner. No write requested",
            ));
        }
        let reply = if skip {
            tag(side, SKIP)
        } else {
            mode.confirm(side)
        };
        port.write_all(&reply)?;
        if mode != Mode::Check && !current {
            port.read_exact(&mut data)?;
            expect(port, tag(side, AFTER))?;
            if data[..WINDOW] != self.window || data[WINDOW..] != self.stock[WINDOW..] {
                return Err(io::Error::other("Scanner readback failed"));
            }
        }
        expect(port, tag(side, DONE))?;
        if !update || side == Side::Left {
            port.write_all(&if install { INSTALL } else { tag(side, STOP) })?;
        }
        Ok(if mode == Mode::Check {
            installed.unwrap()
        } else {
            mode
        })
    }
}

pub struct Update<'a>(Plan<'a>);

impl<'a> Update<'a> {
    pub fn new(stock: &'a [u8], image: &[u8]) -> Result<Self, &'static str> {
        Plan::new(Side::Right, stock, Mode::Bright, Some(image)).map(Self)
    }

    pub fn run(mut self, port: &mut (impl Read + Write), enter_loader: bool) -> io::Result<()> {
        self.0.transfer(port, true, false)?;
        self.0.side = Side::Left;
        self.0.transfer(port, true, enter_loader)?;
        Ok(())
    }
}

fn expect(port: &mut impl Read, tag: [u8; 8]) -> io::Result<()> {
    let mut bytes = [0; 8];
    port.read_exact(&mut bytes)?;
    if bytes != tag {
        return Err(io::Error::other("Unexpected scanner recovery response"));
    }
    Ok(())
}
