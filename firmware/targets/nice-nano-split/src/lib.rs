#![no_std]
#![cfg_attr(not(target_os = "none"), forbid(unsafe_code))]

pub type Matrix<const N: usize> = split_radio::Matrix<corne::Corne<N>>;

#[cfg(any(
    test,
    all(target_os = "none", feature = "nice-view", not(feature = "left"))
))]
mod signal;

#[cfg(all(feature = "nice-view", any(test, target_os = "none")))]
mod screen_sync;

#[cfg(target_os = "none")]
pub mod device;

#[cfg(test)]
mod tests {
    use super::*;
    use split_matrix::Columns;
    type Corne = corne::Corne<5>;

    #[test]
    fn both_halves_match_the_manifest() {
        fn check<const N: usize>(board: &keyboards::Keyboard) {
            let mut matrix = Matrix::<N>::default();
            let full = (1 << N) - 1;
            let all = [full, full, full, corne::thumb_mask(N)];
            matrix.receive(0, all);
            let mut expected = [0; 4];
            for key in board.keys {
                expected[key.row as usize] |= 1 << key.column;
            }
            assert_eq!(matrix.sample(0, all), expected);
        }
        for board in keyboards::ALL {
            match board.firmware.first().and_then(|f| f.shield) {
                Some(keyboards::Shield::Corne5) => check::<5>(board),
                Some(keyboards::Shield::Corne6) => check::<6>(board),
                None => {}
            }
        }
        assert_eq!(Corne::join(1, 1), 1 << 1 | 1 << 10);
        assert_eq!(Corne::join(16, 16), 1 << 5 | 1 << 6);
    }

    #[test]
    fn dropped_link_releases_only_right_keys_across_wrap() {
        let mut matrix = Matrix::<5>::default();
        matrix.receive(u32::MAX - 30, [1; 4]);
        assert_eq!(matrix.sample(28, [1; 4]), [1026; 4]);
        assert_eq!(matrix.sample(29, [1; 4]), [2; 4]);
        matrix.receive(30, [16; 4]);
        assert_eq!(matrix.sample(30, [1; 4]), [66; 4]);
    }
}
