use crate::app::State;
use rune::{Color, El, Shape, el};

type Point = [f32; 2];

fn distance(a: Point, b: Point) -> f32 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}

// Limit the spline tangent near flat runs to keep the case edges straight.
fn tangent(a: f32, b: f32) -> f32 {
    let limit = 2.25 * a.abs().min(b.abs());
    ((a + b) * 0.5).clamp(-limit, limit)
}

fn sample(points: &[Point], i: usize, t: f32) -> Point {
    let n = points.len();
    let [a, b, c, d] = [i + n - 1, i, i + 1, i + 2].map(|j| points[j % n]);
    [0, 1].map(|k| {
        let slope = tangent(b[k] - a[k], c[k] - b[k]);
        let next = tangent(c[k] - b[k], d[k] - c[k]);
        let delta = c[k] - b[k];
        b[k] + t
            * (slope + t * (3.0 * delta - 2.0 * slope - next + t * (slope + next - 2.0 * delta)))
    })
}

fn interpolate(points: &[Point], anchors: &[(usize, Color)]) -> Vec<(Point, Color)> {
    let mut samples = Vec::new();
    let mut arc = Vec::new();
    for (i, &(start, color)) in anchors.iter().enumerate() {
        let (end, next) = anchors[(i + 1) % anchors.len()];
        let mut last = points[start];
        let mut length = 0.0;
        arc.clear();
        for j in start..if end == 0 { points.len() } else { end } {
            let target = points[(j + 1) % points.len()];
            let steps = if color == next {
                12
            } else {
                (distance(points[j], target).ceil() as usize).clamp(8, 256)
            };
            for step in 0..steps {
                let point = sample(points, j, step as f32 / steps as f32);
                length += distance(last, point);
                arc.push((point, length));
                last = point;
            }
        }
        length += distance(last, points[end]);
        let a = color.to_oklab();
        let b = next.to_oklab();
        for &(point, offset) in &arc {
            let shade = if offset == 0.0 || color == next {
                color
            } else {
                let t = offset / length;
                let eased = t * (0.25 + 0.75 * t * (3.0 - 2.0 * t));
                Color::from_oklab(std::array::from_fn(|k| a[k] + (b[k] - a[k]) * eased))
            };
            samples.push((point, shade));
        }
    }
    samples
}

fn ribbon(points: &[Point], anchors: &[(usize, Color)], width: f32) -> Shape {
    let samples = interpolate(points, anchors);
    let n = samples.len();
    let edge = |i: usize| {
        let [a, [x, y], b] = [i + n - 1, i, i + 1].map(|j| samples[j % n].0);
        let scale = width * 0.5 / distance(a, b).max(f32::EPSILON);
        let dx = (a[1] - b[1]) * scale;
        let dy = (b[0] - a[0]) * scale;
        [[x + dx, y + dy], [x - dx, y - dy]]
    };
    let mut vertices = Vec::with_capacity(n * 6);
    let mut shades = Vec::with_capacity(n * 2);
    let mut last = edge(n - 1);
    for (i, &(_, color)) in samples.iter().enumerate() {
        let [a, b] = last;
        let [c, d] = edge(i);
        vertices.extend([a, b, c, c, b, d]);
        let prev = samples[(i + n - 1) % n].1;
        shades.extend([prev.mix(color, 1.0 / 3.0), prev.mix(color, 2.0 / 3.0)]);
        last = [c, d];
    }
    Shape::new().triangles(vertices, shades)
}

pub fn ring(
    hover: Color,
    strip: &keyboards::Strip,
    bounds: [f32; 4],
    unit: f32,
    glow: impl Fn(u16) -> Color,
    paint: impl Fn(&mut State, u16) + Clone + 'static,
) -> El {
    let screen = |[x, y]: Point| [(x - bounds[0]) * unit, (y - bounds[1]) * unit];
    let points: Vec<Point> = strip.outline.iter().copied().map(screen).collect();
    let n = points.len();
    let mut path = Vec::with_capacity(n + strip.bends.len());
    let mut anchors = Vec::with_capacity(n);
    let mut bends = strip.bends.iter().copied().peekable();
    for (i, &point) in points.iter().enumerate() {
        anchors.push((path.len(), glow(strip.first + i as u16)));
        path.push(point);
        while let Some((_, x, y)) = bends.next_if(|&(at, _, _)| usize::from(at) == i) {
            path.push(screen([x, y]));
        }
    }
    let mut line = el()
        .absolute(0.0, 0.0)
        .size(bounds[2] * unit, bounds[3] * unit)
        .shape(ribbon(&path, &anchors, 0.13 * unit));
    for (i, &point) in points.iter().enumerate() {
        let a = points[(i + n - 1) % n];
        let b = points[(i + 1) % n];
        let length = distance(a, point).max(distance(point, b));
        let height = 0.32 * unit;
        let led = strip.first + i as u16;
        let paint = paint.clone();
        line = line.child(
            el().key(format!("glow/{led}"))
                .role("button")
                .label(tr!(
                    "keyboard.strip_name_led_number",
                    strip_name = strip.name,
                    number = i + 1
                ))
                .focusable(true)
                .size(length, height)
                .absolute(point[0] - length / 2.0, point[1] - height / 2.0)
                .rotate((b[1] - a[1]).atan2(b[0] - a[0]))
                .radius(height / 2.0)
                .hover_fill(hover)
                .on_press(move |s: &mut State| paint(s, led)),
        );
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bends_keep_the_edge_flat_and_the_blend_continuous() {
        let points = [[0., 0.], [10., 0.], [10., 10.], [0., 10.]];
        let samples = interpolate(
            &points,
            &[(0, Color::WHITE), (2, Color::BLACK), (3, Color::BLACK)],
        );
        assert!(samples[..=10].iter().all(|(p, _)| p[1] == 0.));
        assert!((samples[10].1.to_oklab()[0] - 0.5).abs() < 0.001);
        assert!(
            samples[..=20]
                .windows(2)
                .all(|pair| pair[0].1.r > pair[1].1.r)
        );
        assert_eq!(samples[20], (points[2], Color::BLACK));
    }

    #[test]
    fn blend_wraps_through_the_first_led() {
        let points = [[0., 0.], [10., 0.], [10., 10.], [0., 10.]];
        let colors = [Color::WHITE, Color::BLACK, Color::WHITE, Color::BLACK];
        let samples = interpolate(&points, &[0, 1, 2, 3].map(|i| (i, colors[i])));
        for i in 0..4 {
            assert_eq!(samples[i * 10], (points[i], colors[i]));
            assert!((samples[i * 10 + 5].1.to_oklab()[0] - 0.5).abs() < 0.001);
        }
        assert_eq!(sample(&points, 3, 1.), points[0]);
    }
}
