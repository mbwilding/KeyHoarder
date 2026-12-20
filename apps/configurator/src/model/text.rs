//! US layout characters for key legends, the picker and typed macro steps.

use super::macros::Step;

const LEFT_SHIFT: u16 = 225;
const PLAIN: &str = "-=[]\\#;'`,./";
const SHIFTED: &str = "_+{}|~:\"~<>?";
const DIGITS: &str = "1234567890";
const SHIFTED_DIGITS: &str = "!@#$%^&*()";

pub fn symbols(usage: u8) -> Option<(&'static str, &'static str)> {
    let (plain, shifted, i) = match usage {
        30..=39 => (DIGITS, SHIFTED_DIGITS, usize::from(usage - 30)),
        45..=56 => (PLAIN, SHIFTED, usize::from(usage - 45)),
        _ => return None,
    };
    Some((&plain[i..=i], &shifted[i..=i]))
}

/// The HID usage for a character and whether Shift is held.
pub fn usage(c: char) -> Option<(u16, bool)> {
    Some(match c {
        'a'..='z' => (4 + (c as u16 - 'a' as u16), false),
        'A'..='Z' => (4 + (c as u16 - 'A' as u16), true),
        '\n' => (40, false),
        '\t' => (43, false),
        ' ' => (44, false),
        '~' => (53, true),
        _ => {
            if let Some(i) = DIGITS.find(c) {
                (30 + i as u16, false)
            } else if let Some(i) = SHIFTED_DIGITS.find(c) {
                (30 + i as u16, true)
            } else if let Some(i) = PLAIN.find(c) {
                (45 + i as u16, false)
            } else {
                (45 + SHIFTED.find(c)? as u16, true)
            }
        }
    })
}

/// Steps that type `text`. Characters outside the layout are returned separately.
pub fn steps(text: &str) -> (Vec<Step>, Vec<char>) {
    let mut out = Vec::new();
    let mut skipped = Vec::new();
    let mut shifted = false;
    for c in text.chars() {
        let Some((code, shift)) = usage(c) else {
            skipped.push(c);
            continue;
        };
        if shift != shifted {
            out.push(if shift {
                Step::Down(LEFT_SHIFT)
            } else {
                Step::Up(LEFT_SHIFT)
            });
            shifted = shift;
        }
        out.push(Step::Tap(code));
    }
    if shifted {
        out.push(Step::Up(LEFT_SHIFT));
    }
    (out, skipped)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_the_us_layout() {
        assert_eq!(usage('a'), Some((4, false)));
        assert_eq!(usage('Z'), Some((29, true)));
        assert_eq!(usage('!'), Some((30, true)));
        assert_eq!(usage(')'), Some((39, true)));
        assert_eq!(usage('#'), Some((32, true)));
        assert_eq!(usage('/'), Some((56, false)));
        assert_eq!(usage('?'), Some((56, true)));
        assert_eq!(usage('\\'), Some((49, false)));
        assert_eq!(usage('|'), Some((49, true)));
        assert_eq!(usage(';'), Some((51, false)));
        assert_eq!(usage('"'), Some((52, true)));
        assert_eq!(usage('é'), None);
    }

    #[test]
    fn holds_shift_across_runs() {
        let (steps, skipped) = steps("Hi é!");
        assert_eq!(
            steps,
            vec![
                Step::Down(225),
                Step::Tap(11),
                Step::Up(225),
                Step::Tap(12),
                Step::Tap(44),
                Step::Down(225),
                Step::Tap(30),
                Step::Up(225),
            ]
        );
        assert_eq!(skipped, vec!['é']);
    }
}
