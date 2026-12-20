//! Randomised checks of triangulate_polygon on star-shaped simple polygons, both orientations.

use plumb_geom::triangulate_polygon;

/// Small deterministic generator (xorshift).
struct Rng(u64);

impl Rng {
    fn next_f64(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % 1_000_000) as f64 / 1_000_000.0
    }
}

fn signed_area2(pts: &[[f64; 2]]) -> f64 {
    let n = pts.len();
    (0..n)
        .map(|i| {
            let a = pts[i];
            let b = pts[(i + 1) % n];
            a[0] * b[1] - b[0] * a[1]
        })
        .sum()
}

/// Star-shaped polygon: angles strictly increasing around the origin, random radii.
fn star_polygon(rng: &mut Rng, n: usize) -> Vec<[f64; 2]> {
    let mut angles: Vec<f64> = (0..n)
        .map(|k| (k as f64 + 0.2 + 0.6 * rng.next_f64()) * std::f64::consts::TAU / n as f64)
        .collect();
    angles.sort_by(|a, b| a.total_cmp(b));
    angles
        .into_iter()
        .map(|t| {
            let r = 1.0 + 4.0 * rng.next_f64();
            [r * t.cos(), r * t.sin()]
        })
        .collect()
}

#[test]
fn random_star_polygons_triangulate_exactly() {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for round in 0..300 {
        let n = 3 + (round % 40);
        let ccw = star_polygon(&mut rng, n);
        let reversed: Vec<[f64; 2]> = ccw.iter().rev().copied().collect();
        for pts in [&ccw, &reversed] {
            let area2 = signed_area2(&ccw).abs();
            let tris = triangulate_polygon(pts);
            assert_eq!(tris.len(), n - 2, "round {round}");
            let mut total = 0.0;
            for t in &tris {
                assert!(t.iter().all(|&i| (i as usize) < n));
                let (a, b, c) = (pts[t[0] as usize], pts[t[1] as usize], pts[t[2] as usize]);
                let cross = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
                assert!(cross > 0.0, "round {round}: clockwise triangle");
                total += cross;
            }
            assert!(
                (total - area2).abs() <= 1e-9 * area2.max(1.0),
                "round {round}: triangle area {total} vs polygon {area2}"
            );
        }
    }
}

#[test]
fn collinear_chains_are_absorbed() {
    // Every edge of a square subdivided into 5 collinear pieces.
    let mut pts = Vec::new();
    for k in 0..5 {
        pts.push([k as f64 / 5.0, 0.0]);
    }
    for k in 0..5 {
        pts.push([1.0, k as f64 / 5.0]);
    }
    for k in 0..5 {
        pts.push([1.0 - k as f64 / 5.0, 1.0]);
    }
    for k in 0..5 {
        pts.push([0.0, 1.0 - k as f64 / 5.0]);
    }
    let tris = triangulate_polygon(&pts);
    // Ear clipping may keep collinear vertices as corners; the area must still be exact.
    assert!(tris.len() <= pts.len() - 2);
    let total: f64 = tris
        .iter()
        .map(|t| {
            let (a, b, c) = (pts[t[0] as usize], pts[t[1] as usize], pts[t[2] as usize]);
            ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])) / 2.0
        })
        .sum();
    assert!((total - 1.0).abs() < 1e-12);
}
