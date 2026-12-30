//! Encrypted configuration service. One 20 byte frame per write or notification.
pub const BASE: u128 = 0x43f50000_1b02_47cc_807e_26474781a72c;
pub const SERVICE: u16 = 0xd816;
pub const CHANNEL: u16 = 0xd817;

pub const fn uuid(id: u16) -> u128 {
    BASE | ((id as u128) << 96)
}

pub const SERVICE_ADVERTISEMENT: [u8; 18] = {
    let mut data = [0; 18];
    data[0] = 17;
    data[1] = 0x07;
    data.split_at_mut(2)
        .1
        .copy_from_slice(&uuid(SERVICE).to_le_bytes());
    data
};
