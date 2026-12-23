use crate::backup::{self, CHUNK, SIZE, protocol::*};
use core::fmt;
use dygma_protocol::Side;

pub enum Transfer<'a> {
    Write(&'a [u8]),
    Read(&'a mut [u8]),
}

#[derive(Debug)]
pub enum Stage {
    Handshake,
    Loader(Side),
    Block(Side, usize),
    Verify(Side),
    Finish,
}

impl fmt::Display for Stage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Handshake => write!(f, "Capture handshake"),
            Self::Loader(side) => write!(f, "{side:?} loader"),
            Self::Block(side, index) => write!(f, "{side:?} block {index}"),
            Self::Verify(side) => write!(f, "{side:?} capture verification"),
            Self::Finish => write!(f, "Capture completion"),
        }
    }
}

#[derive(Debug)]
pub enum Error<E> {
    Size,
    Transfer(Stage, E),
    Mismatch(Stage),
}

impl<E: fmt::Display> fmt::Display for Error<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Size => write!(f, "Expected two complete capture buffers"),
            Self::Transfer(stage, error) => write!(f, "{stage} failed ({error})"),
            Self::Mismatch(stage) => write!(f, "{stage} mismatch"),
        }
    }
}

impl<E: core::error::Error> core::error::Error for Error<E> {}

pub fn receive<E>(
    reference: &[u8],
    captures: [&mut [u8]; 2],
    mut io: impl FnMut(Transfer<'_>) -> Result<(), E>,
) -> Result<(), Error<E>> {
    if captures.iter().any(|data| data.len() != SIZE) {
        return Err(Error::Size);
    }
    let mut exchange = |request: &[u8], data: &mut [u8], expected: [u8; 8], stage: Stage| {
        let mut reply = [0; 8];
        let result = (|| {
            if !request.is_empty() {
                io(Transfer::Write(request))?;
            }
            if !data.is_empty() {
                io(Transfer::Read(data))?;
            }
            io(Transfer::Read(&mut reply))
        })();
        if let Err(error) = result {
            return Err(Error::Transfer(stage, error));
        }
        if reply != expected {
            return Err(Error::Mismatch(stage));
        }
        Ok(())
    };
    exchange(&HELLO, &mut [], READY, Stage::Handshake)?;
    let result = (|| {
        for (i, data) in captures.into_iter().enumerate() {
            let side = [Side::Left, Side::Right][i];
            exchange(&START[i], &mut [], START[i], Stage::Loader(side))?;
            for (index, chunk) in data.as_chunks_mut::<CHUNK>().0.iter_mut().enumerate() {
                let request = block(i, index);
                exchange(&request, chunk, request, Stage::Block(side, index))?;
            }
            backup::verify(data, reference).map_err(|_| Error::Mismatch(Stage::Verify(side)))?;
        }
        exchange(&[], &mut [], END, Stage::Finish)
    })();
    let stop = io(Transfer::Write(&STOP));
    result?;
    stop.map_err(|error| Error::Transfer(Stage::Finish, error))
}

pub fn survey<E>(
    mut io: impl FnMut(Transfer<'_>) -> Result<(), E>,
) -> Result<backup::pairing::Report, Error<E>> {
    let mut reply = [0; 8];
    io(Transfer::Write(&HELLO))
        .and_then(|_| io(Transfer::Read(&mut reply)))
        .map_err(|e| Error::Transfer(Stage::Handshake, e))?;
    if reply != READY {
        return Err(Error::Mismatch(Stage::Handshake));
    }
    io(Transfer::Write(&SURVEY))
        .and_then(|_| io(Transfer::Read(&mut reply)))
        .map_err(|e| Error::Transfer(Stage::Finish, e))?;
    io(Transfer::Write(&STOP)).map_err(|e| Error::Transfer(Stage::Finish, e))?;
    backup::pairing::Report::decode(reply).ok_or(Error::Mismatch(Stage::Finish))
}
