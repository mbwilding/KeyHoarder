//! Reads a QEMU `cpu,exec` trace of the RF replay and reports its lowest stack pointer.

use std::io::{self, BufRead};

const TOP: u32 = 0x2002_0000;
const MARKER: &str = "rf_replay7success";

fn stack(mut input: impl BufRead, floor: u32) -> io::Result<u32> {
    assert!((0x2000_9400..TOP).contains(&floor));
    let mut low = TOP;
    let mut line = String::new();
    let mut success = false;
    while input.read_line(&mut line)? != 0 {
        if line.starts_with("R12=") {
            let field = line.split_ascii_whitespace().nth(1).unwrap();
            let sp = u32::from_str_radix(field.strip_prefix("R13=").unwrap(), 16).unwrap();
            assert!((floor..=TOP).contains(&sp), "invalid SP {sp:#x}");
            low = low.min(sp);
        } else if line.starts_with("Trace ") && line.trim_end().ends_with(MARKER) {
            success = true;
        }
        line.clear();
    }
    assert!(success && low < TOP, "incomplete CPU trace");
    Ok(low)
}

fn main() -> io::Result<()> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let [flag, floor] = args.as_slice() else {
        panic!("usage: rf-trace --rf-stack <floor in hex>");
    };
    assert_eq!(flag, "--rf-stack");
    let floor = u32::from_str_radix(floor, 16).unwrap();
    let low = stack(io::stdin().lock(), floor)?;
    println!(
        "lowest SP {low:#x}, stack {} bytes, spare {} bytes",
        TOP - low,
        low - floor
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lowest_stack_pointer_after_success() {
        let trace = "R12=00000000 R13=2001ff00\nR12=00000000 R13=2001fe80\nTrace 0: 0x0 [00000000/00001000/00000000/00000000] rf_replay7success\n";
        assert_eq!(stack(trace.as_bytes(), 0x2001_0000).unwrap(), 0x2001_fe80);
    }

    #[test]
    #[should_panic(expected = "incomplete CPU trace")]
    fn missing_success_marker() {
        stack("R12=00000000 R13=2001ff00\n".as_bytes(), 0x2001_0000).unwrap();
    }
}
