//! Keycap outlines from the manifest, turned into polygons in points.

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

/// The leftmost x where the outline crosses the horizontal line at `y`.
pub fn left_at(points: &[Point], y: f32) -> f32 {
    let n = points.len();
    (0..n)
        .filter_map(|i| {
            let (a, b) = (points[i], points[(i + 1) % n]);
            let crosses = (a[1] <= y) != (b[1] <= y);
            crosses.then(|| a[0] + (y - a[1]) / (b[1] - a[1]) * (b[0] - a[0]))
        })
        .fold(f32::INFINITY, f32::min)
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
    fn left_edge_follows_a_slant() {
        let wedge = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [4.0, 10.0]];
        assert_eq!(left_at(&wedge, 5.0), 2.0);
        assert_eq!(left_at(&wedge, 20.0), f32::INFINITY);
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
