use crate::bonds::COUNT;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Select(u8),
    Disconnect,
    Clear(u8),
}

pub fn command(action: u8, active: Option<u8>, saved: [bool; COUNT]) -> Option<Command> {
    match action {
        0..=4 if active == Some(action) => Some(Command::Disconnect),
        0..=4 => Some(Command::Select(action)),
        5..=9 if saved[usize::from(action - 5)] => Some(Command::Clear(action - 5)),
        _ => None,
    }
}

#[test]
fn each_action_is_scoped_to_its_own_slot() {
    use Command::*;
    for slot in 0..5 {
        assert_eq!(command(slot, None, [false; COUNT]), Some(Select(slot)));
        assert_eq!(command(slot, Some(slot), [true; COUNT]), Some(Disconnect));
        assert_eq!(command(slot + 5, None, [false; COUNT]), None);
        assert_eq!(command(slot + 5, Some(3), [true; COUNT]), Some(Clear(slot)));
    }
    assert_eq!(command(10, None, [true; COUNT]), None);
}
