use image::{
    AnimationDecoder, DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits, RgbaImage,
    codecs::gif::GifDecoder, imageops,
};
use keyboard_screens::{HEIGHT, MAX_FRAMES, MAX_PIXELS, Media, WIDTH};
use std::io::Cursor;

pub const MAX_BYTES: usize = 16 * 1024 * 1024;

fn fit(w: u32, h: u32, budget: usize) -> (u32, u32) {
    let mut ratio = (f64::from(WIDTH) / f64::from(w)).min(f64::from(HEIGHT) / f64::from(h));
    ratio = ratio.min((budget as f64 / (f64::from(w) * f64::from(h))).sqrt());
    (
        (f64::from(w) * ratio).floor().max(1.) as u32,
        (f64::from(h) * ratio).floor().max(1.) as u32,
    )
}

fn sample(img: &RgbaImage) -> RgbaImage {
    let (w, h) = fit(img.width(), img.height(), MAX_PIXELS);
    imageops::thumbnail(img, w, h)
}

#[cfg(test)]
fn convert(bytes: &[u8]) -> Option<Media> {
    convert_to_fit(bytes, MAX_PIXELS)
}

pub fn convert_to_fit(bytes: &[u8], budget: usize) -> Option<Media> {
    if bytes.len() > MAX_BYTES {
        return None;
    }
    let mut limits = Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(128 * 1024 * 1024);
    let mut input = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut frames = Vec::new();
    match input.format()? {
        ImageFormat::Gif => {
            let mut decoder = GifDecoder::new(Cursor::new(bytes)).ok()?;
            decoder.set_limits(limits).ok()?;
            let (w, h) = decoder.dimensions();
            let pixels = u64::from(w) * u64::from(h);
            if pixels == 0 || pixels > 16_777_216 {
                return None;
            }
            for frame in decoder.into_frames() {
                if frames.len() >= 300 || (frames.len() + 1) as u64 * pixels > 100_000_000 {
                    return None;
                }
                let frame = frame.ok()?;
                let (num, den) = frame.delay().numer_denom_ms();
                let ms = (num / den).clamp(10, 2550);
                frames.push((sample(frame.buffer()), ms));
            }
        }
        ImageFormat::Png | ImageFormat::Jpeg => {
            input.limits(limits);
            let mut decoder = input.into_decoder().ok()?;
            let orientation = decoder.orientation().ok()?;
            let mut img = DynamicImage::from_decoder(decoder).ok()?;
            img.apply_orientation(orientation);
            frames.push((sample(&img.into_rgba8()), 100));
        }
        _ => return None,
    }
    pack(&frames, budget)
}

fn pack(frames: &[(RgbaImage, u32)], budget: usize) -> Option<Media> {
    let count = frames.len().min(MAX_FRAMES);
    let first = &frames.first()?.0;
    let (w, h) = fit(first.width(), first.height(), budget / count);
    if (w * h) as usize * count > budget {
        return None;
    }
    let bounds = |i: usize| i * frames.len() / count;
    let mut ticks = [0; MAX_FRAMES];
    for (i, tick) in ticks[..count].iter_mut().enumerate() {
        let ms = frames[bounds(i)..bounds(i + 1)]
            .iter()
            .map(|(_, ms)| ms)
            .sum::<u32>();
        *tick = ms.div_ceil(10).clamp(7, 255) as u8;
    }
    let mut media = Media::new(w as u8, h as u8, &ticks[..count])?;
    const BAYER: [[u16; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];
    for i in 0..count {
        let img = imageops::resize(&frames[bounds(i)].0, w, h, imageops::FilterType::Triangle);
        let dark_icon = img.pixels().any(|p| p[3] < 32)
            && img
                .pixels()
                .filter(|p| p[3] > 128)
                .all(|p| p[0].max(p[1]).max(p[2]) < 128);
        for (x, y, p) in img.enumerate_pixels() {
            let [r, g, b, a] = p.0.map(u16::from);
            let grey = (54 * r + 183 * g + 19 * b) / 256;
            let value = if dark_icon { 255 - grey } else { grey } * a / 255;
            if value > 8 + 16 * BAYER[y as usize % 4][x as usize % 4] {
                media.set((i * h as usize + y as usize) * w as usize + x as usize);
            }
        }
    }
    Some(media)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Delay, Frame, Rgba, codecs::gif::GifEncoder};
    #[test]
    fn png_and_jpeg_fit_the_display_and_bad_data_is_refused() {
        for format in [ImageFormat::Png, ImageFormat::Jpeg] {
            let source = RgbaImage::from_fn(120, 60, |x, _| {
                if x < 60 {
                    Rgba([0, 0, 0, 255])
                } else {
                    Rgba([255; 4])
                }
            });
            let mut file = Cursor::new(Vec::new());
            DynamicImage::ImageRgba8(source)
                .write_to(&mut file, format)
                .unwrap();
            let art = convert(file.get_ref()).unwrap();
            assert_eq!((art.width(), art.height(), art.frames()), (68, 34, 1));
            assert!(!art.pixel(1));
            assert!(art.pixel(65));
        }
        assert!(convert(b"GIF89a").is_none());
    }
    #[test]
    fn gif_loops_at_its_frame_delays_and_downsamples_long_animations() {
        for n in [2, 20] {
            let mut bytes = Vec::new();
            {
                let mut encoder = GifEncoder::new(&mut bytes);
                for i in 0..n {
                    let value = if i == 0 { 0 } else { 255 };
                    let img = RgbaImage::from_pixel(40, 40, Rgba([value, value, value, 255]));
                    encoder
                        .encode_frame(Frame::from_parts(
                            img,
                            0,
                            0,
                            Delay::from_numer_denom_ms(100, 1),
                        ))
                        .unwrap();
                }
            }
            let art = convert(&bytes).unwrap();
            assert_eq!(art.frames(), n.min(MAX_FRAMES));
            let pixels = usize::from(art.width()) * usize::from(art.height());
            assert!(pixels * art.frames() <= MAX_PIXELS);
            assert!(!art.pixel(0));
            assert!(art.pixel(pixels));
            assert_eq!(art.frame(0), 0);
            assert_eq!(art.frame((n / art.frames() * 100) as u64), 1);
            assert_eq!(art.frame((n * 100) as u64), 0);
        }
    }
}
