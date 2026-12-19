//! The macro table: programs of byte coded steps, each ended by zero.

/// Key codes from here need two bytes in a macro.
const WIDE: u16 = 256;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Delay(u16),
    Down(u16),
    Up(u16),
    Tap(u16),
    /// A step the editor does not model, kept byte for byte.
    Other(Vec<u8>),
}

pub type Macro = Vec<Step>;

fn word(bytes: &[u8], at: &mut usize) -> Option<u16> {
    let pair = bytes.get(*at..*at + 2)?;
    *at += 2;
    Some(u16::from_be_bytes([pair[0], pair[1]]))
}

fn byte(bytes: &[u8], at: &mut usize) -> Option<u8> {
    let b = *bytes.get(*at)?;
    *at += 1;
    Some(b)
}

fn step(bytes: &[u8], at: &mut usize) -> Option<Option<Step>> {
    let start = *at;
    let op = byte(bytes, at)?;
    Some(Some(match op {
        0 => return Some(None),
        2 => Step::Delay(word(bytes, at)?),
        3 => Step::Down(word(bytes, at)?),
        4 => Step::Up(word(bytes, at)?),
        5 => Step::Tap(word(bytes, at)?),
        6 => Step::Down(byte(bytes, at)?.into()),
        7 => Step::Up(byte(bytes, at)?.into()),
        8 => Step::Tap(byte(bytes, at)?.into()),
        1 => {
            word(bytes, at)?;
            Step::Other(bytes[start..*at].to_vec())
        }
        9..=11 => Step::Other(vec![op]),
        12 => {
            while word(bytes, at)? != 0 {}
            Step::Other(bytes[start..*at].to_vec())
        }
        13 => {
            while byte(bytes, at)? != 0 {}
            Step::Other(bytes[start..*at].to_vec())
        }
        _ => return None,
    }))
}

/// Reads programs until an empty one or the end of the table. A malformed tail is dropped.
pub fn parse(bytes: &[u8]) -> Vec<Macro> {
    let mut macros = Vec::new();
    let mut at = 0;
    loop {
        let mut program = Macro::new();
        loop {
            match step(bytes, &mut at) {
                Some(Some(s)) => program.push(s),
                Some(None) => break,
                None => return macros,
            }
        }
        if program.is_empty() {
            return macros;
        }
        macros.push(program);
    }
}

fn key(out: &mut Vec<u8>, narrow: u8, code: u16) {
    if code < WIDE {
        out.extend([narrow, code as u8]);
    } else {
        out.push(narrow - 3);
        out.extend(code.to_be_bytes());
    }
}

pub fn encode_macro(program: &[Step]) -> Vec<u8> {
    let mut out = Vec::new();
    for step in program {
        match step {
            Step::Delay(ms) => {
                out.push(2);
                out.extend(ms.to_be_bytes());
            }
            Step::Down(code) => key(&mut out, 6, *code),
            Step::Up(code) => key(&mut out, 7, *code),
            Step::Tap(code) => key(&mut out, 8, *code),
            Step::Other(bytes) => out.extend(bytes),
        }
    }
    out.push(0);
    out
}

/// The whole table, zero filled. `None` when the programs do not fit in `size` bytes.
pub fn encode(macros: &[Macro], size: usize) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(size);
    for program in macros {
        // An empty program would end the table, so it holds a zero delay.
        if program.is_empty() {
            out.extend(encode_macro(&[Step::Delay(0)]));
        } else {
            out.extend(encode_macro(program));
        }
    }
    out.push(0);
    if out.len() > size {
        return None;
    }
    out.resize(size, 0);
    Some(out)
}

pub fn used(macros: &[Macro]) -> usize {
    macros
        .iter()
        .map(|m| {
            if m.is_empty() {
                4
            } else {
                encode_macro(m).len()
            }
        })
        .sum::<usize>()
        + 1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_every_step_kind() {
        let macros = vec![
            vec![
                Step::Down(0xe1),
                Step::Tap(4),
                Step::Up(0xe1),
                Step::Delay(300),
                Step::Tap(0x48e9),
                Step::Down(0x4454),
                Step::Up(0x4454),
            ],
            vec![Step::Other(vec![1, 0, 20]), Step::Other(vec![13, 4, 5, 0])],
            vec![Step::Other(vec![12, 1, 0, 0, 0]), Step::Other(vec![9])],
        ];
        let bytes = encode(&macros, 2048).unwrap();
        assert_eq!(bytes.len(), 2048);
        assert_eq!(&bytes[..5], &[6, 0xe1, 8, 4, 7]);
        assert_eq!(parse(&bytes), macros);
        assert_eq!(
            used(&macros),
            bytes.iter().rposition(|&b| b != 0).unwrap() + 3
        );
    }

    #[test]
    fn empty_tables_and_bad_tails() {
        assert!(parse(&[0; 16]).is_empty());
        assert!(parse(&[]).is_empty());
        assert_eq!(parse(&[8, 4, 0, 99, 1]), vec![vec![Step::Tap(4)]]);
        assert_eq!(parse(&[8, 4, 0, 5, 1]), vec![vec![Step::Tap(4)]]);
    }

    #[test]
    fn empty_programs_keep_their_slot_and_size_is_enforced() {
        let bytes = encode(&[vec![], vec![Step::Tap(5)]], 64).unwrap();
        assert_eq!(
            parse(&bytes),
            vec![vec![Step::Delay(0)], vec![Step::Tap(5)]]
        );
        assert!(encode(&[vec![Step::Tap(5); 40]], 64).is_none());
        assert!(encode(&[vec![Step::Tap(5); 31]], 64).is_some());
    }
}
