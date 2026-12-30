use keyboard_screens::Surface;
pub use keyboard_screens::{FRAME_MS, View};
use keyboard_screens::{HEIGHT, Layout, WIDTH};
use rune::Pixels;

#[derive(PartialEq, Eq)]
pub struct Frame([bool; WIDTH as usize * HEIGHT as usize]);

impl Frame {
    pub const WHITE: Self = Self([true; WIDTH as usize * HEIGHT as usize]);
}

impl Surface for Frame {
    fn clear(&mut self) {
        self.0.fill(true);
    }
    fn invert(&mut self) {
        for pixel in &mut self.0 {
            *pixel = !*pixel;
        }
    }
    fn pixel(&mut self, x: usize, y: usize, white: bool) {
        self.0[y * usize::from(WIDTH) + x] = white;
    }
    fn white(&self, x: usize, y: usize) -> bool {
        self.0[y * usize::from(WIDTH) + x]
    }
}

pub fn pixels(view: View, layout: &Layout, ms: u64) -> Pixels {
    let mut frame = Frame::WHITE;
    view.render_layout(&mut frame, layout, ms);
    let mut rgba = Vec::with_capacity(usize::from(WIDTH) * usize::from(HEIGHT) * 4);
    for y in 0..usize::from(HEIGHT) {
        for x in 0..usize::from(WIDTH) {
            let c = if frame.white(x, y) { 255 } else { 0 };
            rgba.extend_from_slice(&[c, c, c, 255]);
        }
    }
    Pixels::from_rgba(WIDTH.into(), HEIGHT.into(), rgba)
}
