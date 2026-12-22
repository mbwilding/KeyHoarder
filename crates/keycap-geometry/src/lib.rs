#![forbid(unsafe_code)]

//! Keycap outlines from the manifest, turned into polygons in points.

pub const GAP: f32 = 0.136;
pub const BASE_RADIUS: f32 = 5.0 / 66.0;

type Point = [f32; 2];

fn area(points: &[Point]) -> f32 {
    let n = points.len();
    (0..n)
        .map(|i| {
            let (a, b) = (points[i], points[(i + 1) % n]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum::<f32>()
        / 2.0
}

fn unit(from: Point, to: Point) -> Point {
    let (dx, dy) = (to[0] - from[0], to[1] - from[1]);
    let len = dx.hypot(dy).max(f32::EPSILON);
    [dx / len, dy / len]
}

/// Moves every edge `by` points towards the inside.
pub fn inset(points: &[Point], by: f32) -> Vec<Point> {
    let n = points.len();
    let side = if area(points) >= 0.0 { 1.0 } else { -1.0 };
    (0..n)
        .map(|i| {
            let (prev, here, next) = (points[(i + n - 1) % n], points[i], points[(i + 1) % n]);
            let (a, b) = (unit(prev, here), unit(here, next));
            let (na, nb) = ([-a[1] * side, a[0] * side], [-b[1] * side, b[0] * side]);
            let cross = a[0] * b[1] - a[1] * b[0];
            if cross.abs() < 1e-4 {
                return [here[0] + na[0] * by, here[1] + na[1] * by];
            }
            let (p, q) = (
                [here[0] + na[0] * by, here[1] + na[1] * by],
                [here[0] + nb[0] * by, here[1] + nb[1] * by],
            );
            let t = ((q[0] - p[0]) * b[1] - (q[1] - p[1]) * b[0]) / cross;
            [p[0] + a[0] * t, p[1] + a[1] * t]
        })
        .collect()
}

/// Replaces each corner with a short curve of about `radius` points.
pub fn rounded(points: &[Point], radius: f32) -> Vec<Point> {
    const STEPS: usize = 5;
    let n = points.len();
    let mut out = Vec::with_capacity(n * (STEPS + 1));
    for i in 0..n {
        let (prev, here, next) = (points[(i + n - 1) % n], points[i], points[(i + 1) % n]);
        let reach = |other: Point| {
            let len = (other[0] - here[0]).hypot(other[1] - here[1]);
            let dir = unit(here, other);
            let d = radius.min(len * 0.45);
            [here[0] + dir[0] * d, here[1] + dir[1] * d]
        };
        let (start, end) = (reach(prev), reach(next));
        for step in 0..=STEPS {
            let t = step as f32 / STEPS as f32;
            let u = 1.0 - t;
            out.push([
                u * u * start[0] + 2.0 * u * t * here[0] + t * t * end[0],
                u * u * start[1] + 2.0 * u * t * here[1] + t * t * end[1],
            ]);
        }
    }
    out
}

pub fn centre(points: &[Point]) -> Point {
    let edges = points.iter().zip(points.iter().cycle().skip(1));
    let mut centre = [0.; 2];
    let mut weight = 0.;
    for (a, b) in edges {
        let cross = a[0] * b[1] - b[0] * a[1];
        weight += cross;
        for i in 0..2 {
            centre[i] += (a[i] + b[i]) * cross;
        }
    }
    if weight.abs() < f32::EPSILON {
        return [0.; 2];
    }
    centre.map(|v| v / (3. * weight))
}

pub fn line_width(points: &[Point], centre: Point, rotation: f32, half_height: f32) -> f32 {
    let (sin, cos) = rotation.sin_cos();
    let project = |p: &Point| {
        let (x, y) = (p[0] - centre[0], p[1] - centre[1]);
        [x * cos + y * sin, y * cos - x * sin]
    };
    let mut room = f32::INFINITY;
    for (a, b) in points.iter().zip(points.iter().cycle().skip(1)) {
        let ([x, y], [next_x, next_y]) = (project(a), project(b));
        if y.abs() <= half_height {
            room = room.min(x.abs());
        }
        if (next_y - y).abs() < f32::EPSILON {
            continue;
        }
        for offset in [-half_height, half_height] {
            let t = (offset - y) / (next_y - y);
            if (0.0..=1.0).contains(&t) {
                room = room.min((x + t * (next_x - x)).abs());
            }
        }
    }
    if room.is_finite() { 2. * room } else { 0. }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inset_shrinks_either_winding() {
        let square = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
        assert_eq!(
            inset(&square, 1.0),
            [[1.0, 1.0], [9.0, 1.0], [9.0, 9.0], [1.0, 9.0]]
        );
        let mut back = square;
        back.reverse();
        let shrunk = inset(&back, 1.0);
        assert!((area(&shrunk).abs() - 64.0).abs() < 1e-3);
    }

    #[test]
    fn mirrored_slants_give_mirrored_centres_and_the_same_room() {
        let wedge = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [4.0, 10.0]];
        let [x, y] = centre(&wedge);
        let width = line_width(&wedge, [x, y], 0., 2.);
        let mirror = wedge.map(|[x, y]| [10. - x, y]);
        let [mx, my] = centre(&mirror);
        let mirrored = line_width(&mirror, [mx, my], 0., 2.);
        assert!(x > 5. && y < 5.);
        assert!((mx + x - 10.).abs() < 0.001);
        assert!((my - y).abs() < 0.001);
        assert!((width - mirrored).abs() < 0.001);
        assert!(width < line_width(&wedge, [x, y], 0., 0.));
    }

    #[test]
    fn tall_face_can_fit_its_label_lengthways() {
        let points = [[0., 0.], [10., 0.], [10., 20.], [0., 20.]];
        let c = centre(&points);
        assert_eq!(c, [5., 10.]);
        assert_eq!(line_width(&points, c, std::f32::consts::FRAC_PI_2, 2.), 20.);
        assert_eq!(line_width(&points, c, 0., 2.), 10.);
    }

    #[test]
    fn rounding_stays_inside_the_corners() {
        let square = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
        let round = rounded(&square, 2.0);
        assert_eq!(round.len(), 24);
        assert!(area(&round) < 100.0 && area(&round) > 95.0);
        assert!(round.iter().flatten().all(|v| (0.0..=10.0).contains(v)));
    }
}
