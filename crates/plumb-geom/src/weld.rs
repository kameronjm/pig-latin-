//! Joins loose triangles into a mesh whose sides fit together (v0.5.0).

use crate::flat::{double_area, is_line, Tri};
use crate::tri::loop_triangles;
use plumb_math::{cross, dot, length, sub, Mesh, Vec3};
use rustc_hash::FxHashMap;

/// Positions closer than this (m) are one vertex; a split point computed twice lands on one vertex.
const WELD: f64 = 1e-7;
/// The same for what is still open after that, as in files with rounded numbers.
const WIDE_WELD: f64 = 1e-6;
/// A crack that is nowhere wider than this (m) is closed.
const CRACK: f64 = 1e-5;
/// Most times that the holes of one surface are closed.
const MAX_ROUNDS: usize = 8;

/// The directed sides of a triangle.
pub(crate) fn sides(t: [u32; 3]) -> [(u32, u32); 3] {
    [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])]
}

/// The mesh with its triangles joined (v0.5.0): corners that are the same point become one, and
/// triangles are split at the corners of others that lie on their sides. So every side of a closed
/// surface belongs to two triangles. Used for shells whose faces were cut on their own.
pub(crate) fn joined(mesh: &Mesh) -> Mesh {
    to_mesh(&triangles_of(mesh, [0.0; 3]), false)
}

/// The triangles of a mesh whose corners exist and are finite, less `shift`. Others are ignored.
pub(crate) fn triangles_of(mesh: &Mesh, shift: Vec3) -> Vec<Tri> {
    let corner = |i: u32| {
        let p = mesh.positions.get(i as usize)?;
        p.iter().all(|x| x.is_finite()).then(|| sub(*p, shift))
    };
    mesh.triangles
        .iter()
        .filter_map(|t| Some([corner(t[0])?, corner(t[1])?, corner(t[2])?]))
        .collect()
}

/// Joins the triangles of the result: corners that are the same point within WELD become one, and
/// no corner is left on the side of another triangle. When they are cut out of a `closed` surface,
/// so that nothing can be missing, a hole that is left is closed too, whatever its width.
pub(crate) fn to_mesh(tris: &[Tri], closed: bool) -> Mesh {
    let mut welder = Welder::default();
    let mut triangles = Vec::with_capacity(tris.len());
    for t in tris {
        let ids = [welder.id(t[0]), welder.id(t[1]), welder.id(t[2])];
        let distinct = ids[0] != ids[1] && ids[1] != ids[2] && ids[0] != ids[2];
        if distinct && !is_line(&ids.map(|i| welder.points[i as usize])) {
            triangles.push(ids);
        }
    }
    let points = welder.points;
    let mut triangles = split_at_corners(&points, triangles, 2.0 * WELD);
    fill_cracks(&points, &mut triangles, false);
    let mut loose = loose_sides(&triangles);
    if !loose.is_empty() {
        // Corners of open sides that are almost the same point become one.
        let mut wide = Welder::within(WIDE_WELD);
        let mut same: Vec<u32> = (0..points.len() as u32).collect();
        let mut first: Vec<u32> = Vec::new();
        for i in loose.iter().flat_map(|&(a, b, _)| [a, b]) {
            let k = wide.id(points[i as usize]) as usize;
            if k == first.len() {
                first.push(i);
            }
            same[i as usize] = first[k];
        }
        let distinct = |t: &[u32; 3]| t[0] != t[1] && t[1] != t[2] && t[0] != t[2];
        let moved = triangles.iter().map(|t| t.map(|i| same[i as usize]));
        triangles = moved.filter(distinct).collect();
        // A hole that is not flat can keep a part of it, which the next round closes.
        let mut before = Vec::new();
        for _ in 0..MAX_ROUNDS {
            if loose.is_empty() || loose == before {
                break;
            }
            before = loose;
            triangles = split_at_corners(&points, triangles, 2.0 * WIDE_WELD);
            fill_cracks(&points, &mut triangles, closed);
            loose = loose_sides(&triangles);
        }
    }
    Mesh {
        positions: points,
        triangles,
    }
}

/// Whether every side of the triangles is used as often in one direction as in the other.
pub(crate) fn is_closed(triangles: &[[u32; 3]]) -> bool {
    loose_sides(triangles).is_empty()
}

/// The sides that the triangles use more often in one direction than in the other, in the direction
/// that is missing, with how often; sorted. A closed surface has none.
fn loose_sides(triangles: &[[u32; 3]]) -> Vec<(u32, u32, i32)> {
    let mut balance: FxHashMap<(u32, u32), i32> = FxHashMap::default();
    for t in triangles {
        for (a, b) in sides(*t) {
            *balance.entry((a.min(b), a.max(b))).or_default() += if a < b { 1 } else { -1 };
        }
    }
    let mut loose: Vec<(u32, u32, i32)> = balance
        .into_iter()
        .filter(|(_, count)| *count != 0)
        .map(|((a, b), count)| {
            if count > 0 {
                (b, a, count)
            } else {
                (a, b, -count)
            }
        })
        .collect();
    loose.sort_unstable();
    loose
}

/// Closes the cracks that are left in a surface: rings of loose sides that are nowhere wider than
/// CRACK. A real hole stays open, unless holes of `any` width are to be closed.
fn fill_cracks(points: &[Vec3], triangles: &mut Vec<[u32; 3]>, any: bool) {
    let mut missing = loose_sides(triangles);
    while let Some((start, mut end, count)) = missing.pop() {
        if count > 1 {
            missing.push((start, end, count - 1));
        }
        let mut ring = vec![start];
        while end != start {
            ring.push(end);
            let Some(k) = missing.iter().position(|side| side.0 == end) else {
                break;
            };
            end = missing[k].1;
            missing[k].2 -= 1;
            if missing[k].2 == 0 {
                missing.swap_remove(k);
            }
        }
        let corners = |t: &[u32; 3]| t.map(|i| points[i as usize]);
        let patch: Vec<[u32; 3]> = ring[1..]
            .windows(2)
            .map(|w| [ring[0], w[0], w[1]])
            .filter(|t| double_area(&corners(t)) > 0.0)
            .collect();
        let thin = |t: &[u32; 3]| {
            let [a, b, c] = corners(t);
            let sides = [sub(b, a), sub(c, b), sub(a, c)].map(length);
            let longest = sides.into_iter().fold(0.0, f64::max);
            length(cross(sub(b, a), sub(c, a))) <= CRACK * longest
        };
        if end == start && patch.iter().all(thin) {
            triangles.extend(patch);
        } else if end == start && any {
            let corners: Vec<Vec3> = ring.iter().map(|&i| points[i as usize]).collect();
            let flat = loop_triangles(&corners);
            triangles.extend(flat.iter().map(|t| t.map(|k| ring[k as usize])));
            if flat.is_empty() {
                // A ring whose sides cross has no triangles, but a fan closes it, too.
                triangles.extend(patch);
            }
        }
    }
}

/// Splits triangles at the corners of others that lie on their sides, which are those closer than
/// `on_side` to them. The cut leaves such corners where a small piece meets a large one. Only the
/// sides that no other triangle shares yet are looked at.
fn split_at_corners(points: &[Vec3], triangles: Vec<[u32; 3]>, on_side: f64) -> Vec<[u32; 3]> {
    let loose: Vec<(u32, u32)> = loose_sides(&triangles)
        .into_iter()
        .map(|(a, b, _)| (a.min(b), a.max(b)))
        .collect();
    if loose.is_empty() {
        return triangles;
    }
    // The corners of the loose sides, in the order of each coordinate, so that a side looks only
    // at those that it can reach along the axis with the fewest.
    let mut ends: Vec<u32> = loose.iter().flat_map(|&(a, b)| [a, b]).collect();
    ends.sort_unstable();
    ends.dedup();
    let at = |i: u32| points[i as usize];
    let along: [Vec<(f64, u32)>; 3] = std::array::from_fn(|k| {
        let mut list: Vec<(f64, u32)> = ends.iter().map(|&i| (at(i)[k], i)).collect();
        list.sort_by(|p, q| p.0.total_cmp(&q.0).then(p.1.cmp(&q.1)));
        list
    });
    // The corners on each side, from its lower index to its higher one.
    let mut on: FxHashMap<(u32, u32), Vec<u32>> = FxHashMap::default();
    for (a, b) in loose {
        let (p, way) = (at(a), sub(at(b), at(a)));
        let len = length(way);
        let reach = |k: usize| -> &[(f64, u32)] {
            let (lo, hi) = (p[k].min(p[k] + way[k]), p[k].max(p[k] + way[k]));
            let first = along[k].partition_point(|e| e.0 < lo - on_side);
            let last = along[k].partition_point(|e| e.0 <= hi + on_side);
            &along[k][first..last]
        };
        let near = (0..3).map(reach).min_by_key(|list| list.len());
        let mut found: Vec<(f64, u32)> = near
            .into_iter()
            .flatten()
            .filter_map(|&(_, i)| {
                let to = sub(at(i), p);
                let far = dot(to, way) / len;
                let off = sub(to, [0, 1, 2].map(|k| way[k] / len * far));
                let inside = far > WELD && far < len - WELD && length(off) <= on_side;
                (inside && i != a && i != b).then_some((far, i))
            })
            .collect();
        if !found.is_empty() {
            found.sort_by(|p, q| p.0.total_cmp(&q.0).then(p.1.cmp(&q.1)));
            on.insert((a, b), found.into_iter().map(|(_, i)| i).collect());
        }
    }
    // The corners on the side from a to b, in that direction.
    let between = |a: u32, b: u32| {
        let mut list = on.get(&(a.min(b), a.max(b))).cloned().unwrap_or_default();
        if a > b {
            list.reverse();
        }
        list
    };
    let mut out = Vec::with_capacity(triangles.len() + on.len());
    for t in triangles {
        // The pieces of this triangle with the corners that lie on their sides. Every split takes
        // one of these corners away, so this ends.
        let mut todo = vec![(t, [0, 1, 2].map(|k| between(t[k], t[(k + 1) % 3])))];
        while let Some((t, mut lists)) = todo.pop() {
            let Some(k) = (0..3).find(|&k| !lists[k].is_empty()) else {
                out.push(t);
                continue;
            };
            let (a, b, c) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
            let mut first = std::mem::take(&mut lists[k]);
            let second = first.split_off(first.len() / 2);
            let Some((&i, second)) = second.split_first() else {
                continue;
            };
            let sound = |t: [u32; 3]| i != c && !is_line(&t.map(at));
            if sound([a, i, c]) && sound([i, b, c]) {
                let (next, last) = (&lists[(k + 1) % 3], &lists[(k + 2) % 3]);
                todo.push(([i, b, c], [second.to_vec(), next.clone(), Vec::new()]));
                todo.push(([a, i, c], [first, Vec::new(), last.clone()]));
            } else {
                // The corner is as good as the third one: the others may still split the side.
                first.extend_from_slice(second);
                lists[k] = first;
                todo.push((t, lists));
            }
        }
    }
    out
}

/// Finds the index of a point, adding it when no point within a distance is known. Points are kept
/// in buckets much larger than that, so a lookup mostly looks at one.
pub(crate) struct Welder {
    pub(crate) points: Vec<Vec3>,
    /// Index of each point by its exact bits: most corners repeat exactly, and this answers them fast.
    exact: FxHashMap<[u64; 3], u32>,
    buckets: FxHashMap<[i64; 3], Vec<u32>>,
    near: f64,
}

impl Default for Welder {
    fn default() -> Welder {
        Welder::within(WELD)
    }
}

impl Welder {
    /// A welder that takes positions within `near` (m) for one.
    fn within(near: f64) -> Welder {
        Welder {
            points: Vec::new(),
            exact: FxHashMap::default(),
            buckets: FxHashMap::default(),
            near,
        }
    }

    /// The side of a bucket.
    fn side(&self) -> f64 {
        10.0 * self.near
    }

    /// The index of p. p must be finite.
    pub(crate) fn id(&mut self, p: Vec3) -> u32 {
        let bits = p.map(f64::to_bits);
        if let Some(&i) = self.exact.get(&bits) {
            return i;
        }
        let bucket = p.map(|x| (x / self.side()).floor() as i64);
        if let Some(i) = self.find(p, bucket) {
            return i;
        }
        let i = self.points.len() as u32;
        self.points.push(p);
        self.exact.insert(bits, i);
        self.buckets.entry(bucket).or_default().push(i);
        i
    }

    /// The first point near p. A point near the edge of its bucket may lie in the next bucket
    /// over, so the buckets looked at are those that p is close to, along each axis.
    fn find(&self, p: Vec3, bucket: [i64; 3]) -> Option<u32> {
        let offsets = [0, 1, 2].map(|k| self.near_offsets(p[k], bucket[k]));
        for dx in offsets[0].iter().flatten().copied() {
            for dy in offsets[1].iter().flatten().copied() {
                for dz in offsets[2].iter().flatten().copied() {
                    let key = [
                        bucket[0].saturating_add(dx),
                        bucket[1].saturating_add(dy),
                        bucket[2].saturating_add(dz),
                    ];
                    for &i in self.buckets.get(&key).into_iter().flatten() {
                        let to = sub(self.points[i as usize], p);
                        if dot(to, to) <= self.near * self.near {
                            return Some(i);
                        }
                    }
                }
            }
        }
        None
    }

    /// The bucket offsets along one axis that can hold a point near the coordinate x, which lies
    /// in bucket `bucket`: always 0, and -1 or +1 when x is close to that edge of the bucket.
    fn near_offsets(&self, x: f64, bucket: i64) -> [Option<i64>; 3] {
        let low = bucket as f64 * self.side();
        let high = low + self.side();
        [
            Some(0),
            (x - low < self.near).then_some(-1),
            (high - x < self.near).then_some(1),
        ]
    }
}
