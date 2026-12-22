//! Acceptance tests for v0.5.0 (docs/ARCHITECTURE.md): faces with holes, points on straight sides,
//! solids touching themselves, trimmed circles, tapered and derived profiles, reference directions.
#![allow(clippy::approx_constant)]

use plumb_geom::{item_mesh, triangulate_polygon, GeomOptions, Mesh};
use plumb_math::{cross, dot, sub};
use plumb_step::StepFile;
use std::collections::{HashMap, HashSet};

type P2 = (f64, f64);
type P3 = [f64; 3];
/// #1 to #3 the origin and the z direction, #10 a profile of 4 x 1 m, #11 a wall of it, 3 m high:
/// x from -2 to 2, y from -0.5 to 0.5, z from 0 to 3.
const WALL: &str = "#1=IFCCARTESIANPOINT((0.,0.,0.));\n#2=IFCAXIS2PLACEMENT3D(#1,$,$);\n\
#3=IFCDIRECTION((0.,0.,1.));\n#10=IFCRECTANGLEPROFILEDEF(.AREA.,$,$,4.,1.);\n\
#11=IFCEXTRUDEDAREASOLID(#10,#2,#3,3.);\n";

/// The outline of the plates: 10 x 6 m, counter-clockwise.
const OUTER: [P2; 4] = [(0., 0.), (10., 0.), (10., 6.), (0., 6.)];

/// Four holes of 1, 1.5, 3 and 0.5 m2, all clockwise. A flag marks a loop written backwards (.F.).
fn holes() -> Vec<(Vec<P2>, bool)> {
    vec![
        (vec![(1., 1.), (1., 2.), (2., 2.), (2., 1.)], false),
        (vec![(5., 1.), (5.5, 3.), (6.5, 1.)], true),
        (
            vec![(7., 3.), (8., 3.), (8., 2.), (9., 2.), (9., 1.), (7., 1.)],
            false,
        ),
        (vec![(3., 4.5), (3.5, 5.), (4., 4.5), (3.5, 4.)], true),
    ]
}

/// The mesh of item `id` of a file made of the DATA lines `data`.
fn mesh(data: &str, id: u64) -> Mesh {
    let text = format!("ISO-10303-21;\nHEADER;\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n{data}ENDSEC;\nEND-ISO-10303-21;\n");
    let file = StepFile::parse(text.as_bytes()).expect("the test file parses");
    item_mesh(&file, id, &GeomOptions::default()).expect("the item has a mesh")
}

/// The signed volume is the given one, positive because the triangles face outwards.
fn assert_volume(mesh: &Mesh, want: f64) {
    let got = mesh.signed_volume();
    assert!((got - want).abs() < 1e-9 * want.max(1.0), "{got} != {want}");
}

/// Each side is used once in each direction, so the mesh is closed. Corners are compared by bits.
fn assert_closed(mesh: &Mesh) {
    let key = |i: u32| mesh.positions[i as usize].map(|x| (x + 0.0).to_bits());
    let mut sides: HashMap<([u64; 3], [u64; 3]), i32> = HashMap::new();
    for t in &mesh.triangles {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            let (a, b) = (key(a), key(b));
            let (side, sign) = if a < b { ((a, b), 1) } else { ((b, a), -1) };
            *sides.entry(side).or_insert(0) += sign;
        }
    }
    assert!(sides.values().all(|&n| n == 0), "the mesh is not closed");
}

/// Every corner of a triangle is one of `corners`, and every one of `corners` is a corner.
fn assert_corners(mesh: &Mesh, corners: &[P3]) {
    let used: Vec<P3> = mesh
        .triangles
        .iter()
        .flatten()
        .map(|&t| mesh.positions[t as usize])
        .collect();
    assert!(
        used.iter().all(|p| corners.contains(p)),
        "a corner that is not in the file"
    );
    assert!(
        corners.iter().all(|c| used.contains(c)),
        "a corner of the file is not used"
    );
}

/// The area of a triangle, from its corners.
fn area_of(t: &[[f64; 2]; 3]) -> f64 {
    let (a, b, c) = (t[0], t[1], t[2]);
    ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])).abs() / 2.0
}

/// The entities of a test file, numbered from 100 on, so that they follow the wall.
struct Step {
    text: String,
    last: u64,
}

impl Step {
    fn new() -> Step {
        Step {
            text: String::new(),
            last: 99,
        }
    }
    fn add(&mut self, body: &str) -> u64 {
        self.last += 1;
        self.text += &format!("#{}={body};\n", self.last);
        self.last
    }
    fn point(&mut self, p: P3) -> u64 {
        self.add(&format!(
            "IFCCARTESIANPOINT(({:?},{:?},{:?}))",
            p[0], p[1], p[2]
        ))
    }
    fn z_axis(&mut self) -> u64 {
        self.add("IFCDIRECTION((0.,0.,1.))")
    }
    /// An IFCARBITRARYCLOSEDPROFILEDEF whose outer curve is the polyline `pts`.
    fn profile(&mut self, pts: &[P2]) -> u64 {
        let ids: Vec<String> = pts
            .iter()
            .map(|p| format!("#{}", self.point([p.0, p.1, 0.0])))
            .collect();
        let line = self.add(&format!("IFCPOLYLINE(({}))", ids.join(",")));
        self.add(&format!("IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,#{line})"))
    }
    /// An IFCFACE whose first loop is the outer bound. A loop with `flip` is written backwards (.F.).
    fn face(&mut self, loops: &[(Vec<P3>, bool)]) -> u64 {
        let mut bounds = Vec::new();
        for (k, (pts, flip)) in loops.iter().enumerate() {
            let mut listed = pts.clone();
            if *flip {
                listed.reverse();
            }
            let ids: Vec<String> = listed
                .iter()
                .map(|&p| format!("#{}", self.point(p)))
                .collect();
            let lp = self.add(&format!("IFCPOLYLOOP(({}))", ids.join(",")));
            let kind = if k == 0 {
                "IFCFACEOUTERBOUND"
            } else {
                "IFCFACEBOUND"
            };
            let orient = if *flip { ".F." } else { ".T." };
            bounds.push(format!("#{}", self.add(&format!("{kind}(#{lp},{orient})"))));
        }
        self.add(&format!("IFCFACE(({}))", bounds.join(",")))
    }
    fn brep(&mut self, faces: &[u64]) -> u64 {
        let list: Vec<String> = faces.iter().map(|f| format!("#{f}")).collect();
        let shell = self.add(&format!("IFCCLOSEDSHELL(({}))", list.join(",")));
        self.add(&format!("IFCFACETEDBREP(#{shell})"))
    }
}

/// The loop `pts` lifted to height `z`.
fn lift(pts: &[P2], z: f64) -> Vec<P3> {
    pts.iter().map(|p| [p.0, p.1, z]).collect()
}

/// The loops of the face at height `z`: the outline, then the holes, each with its flag.
fn cap(outer: &[P2], holes: &[(Vec<P2>, bool)], z: f64) -> Vec<(Vec<P3>, bool)> {
    std::iter::once((outer.to_vec(), false))
        .chain(holes.iter().cloned())
        .map(|(p, f)| (lift(&p, z), f))
        .collect()
}

/// A plate of thickness `h` on `outer` with `holes` as one faceted brep: a top and a bottom face,
/// and a quad (a, b, b up, a up) for each side a to b of each loop, facing away from the material.
fn plate(s: &mut Step, outer: &[P2], holes: &[(Vec<P2>, bool)], h: f64) -> u64 {
    let mut bottom = cap(outer, holes, 0.0);
    for (pts, _) in bottom.iter_mut() {
        pts.reverse();
    }
    let mut faces = vec![s.face(&cap(outer, holes, h)), s.face(&bottom)];
    let loops: Vec<Vec<P2>> = std::iter::once(outer.to_vec())
        .chain(holes.iter().map(|x| x.0.clone()))
        .collect();
    for pts in &loops {
        for k in 0..pts.len() {
            let (a, b) = (pts[k], pts[(k + 1) % pts.len()]);
            let quad = vec![
                [a.0, a.1, 0.0],
                [b.0, b.1, 0.0],
                [b.0, b.1, h],
                [a.0, a.1, h],
            ];
            faces.push(s.face(&[(quad, false)]));
        }
    }
    s.brep(&faces)
}

/// Every corner of the plate of `plate`, at the bottom and at the top.
fn plate_corners(outer: &[P2], holes: &[(Vec<P2>, bool)], h: f64) -> Vec<P3> {
    let mut all = lift(outer, 0.0);
    all.extend(lift(outer, h));
    for (hole, _) in holes {
        all.extend(lift(hole, 0.0));
        all.extend(lift(hole, h));
    }
    all
}

#[test]
fn a_plate_with_four_holes_has_the_corners_of_its_loops_and_a_closed_mesh() {
    // 60 m2 less holes of 1, 1.5, 3 and 0.5 m2 is 54 m2; 0.2 m thick, the volume is 10.8 m3.
    // Top and bottom have 21 corners in all and 4 holes: 21 + 2 * 4 - 2 = 27 triangles each.
    // The 21 sides are walls of 2 triangles each: 42 more.
    let mut s = Step::new();
    let brep = plate(&mut s, &OUTER, &holes(), 0.2);
    let m = mesh(&s.text, brep);
    assert_volume(&m, 10.8);
    assert_closed(&m);
    assert_eq!(m.triangles.len(), 2 * 27 + 42);
    assert_corners(&m, &plate_corners(&OUTER, &holes(), 0.2));
}

#[test]
fn a_face_with_holes_is_triangulated_into_n_plus_2h_minus_2_triangles() {
    // The top face alone: 21 corners and 4 holes give 21 + 8 - 2 = 27 triangles; its area is 54 m2.
    let mut s = Step::new();
    let face = s.face(&cap(&OUTER, &holes(), 0.2));
    let cfs = s.add(&format!("IFCCONNECTEDFACESET((#{face}))"));
    let model = s.add(&format!("IFCFACEBASEDSURFACEMODEL((#{cfs}))"));
    let m = mesh(&s.text, model);
    assert_eq!(m.triangles.len(), 27);
    assert!((m.surface_area() - 54.0).abs() < 1e-9);
    let top: Vec<P3> = plate_corners(&OUTER, &holes(), 0.2)
        .into_iter()
        .filter(|p| p[2] > 0.1)
        .collect();
    assert_corners(&m, &top);
}

#[test]
fn a_polygonal_face_set_with_voids_is_triangulated_the_same_way() {
    // The same top face as a face set: 27 triangles, 54 m2, and the corners of its loops only.
    let mut s = Step::new();
    let mut coords = lift(&OUTER, 0.0);
    let mut voids = Vec::new();
    for (hole, _) in holes() {
        let first = coords.len() + 1;
        let ids: Vec<String> = (first..first + hole.len()).map(|i| i.to_string()).collect();
        voids.push(format!("({})", ids.join(",")));
        coords.extend(lift(&hole, 0.0));
    }
    let points: Vec<String> = coords
        .iter()
        .map(|p| format!("({:?},{:?},{:?})", p[0], p[1], p[2]))
        .collect();
    let list = s.add(&format!("IFCCARTESIANPOINTLIST3D(({}))", points.join(",")));
    let face = s.add(&format!(
        "IFCINDEXEDPOLYGONALFACEWITHVOIDS((1,2,3,4),({}))",
        voids.join(",")
    ));
    let set = s.add(&format!("IFCPOLYGONALFACESET(#{list},.F.,(#{face}),$)"));
    let m = mesh(&s.text, set);
    assert_eq!(m.triangles.len(), 27);
    assert!((m.surface_area() - 54.0).abs() < 1e-9);
    assert_corners(&m, &coords);
}

#[test]
fn a_hole_that_touches_the_outline_or_another_hole_still_gives_the_right_volume() {
    // A triangle of 1 m2 touching the right side at (10, 3): 60 - 1 = 59 m2 at 0.2 m is 11.8 m3.
    let mut s = Step::new();
    let touching = vec![(vec![(9., 4.), (10., 3.), (9., 2.)], false)];
    let brep = plate(&mut s, &OUTER, &touching, 0.2);
    let m = mesh(&s.text, brep);
    assert_volume(&m, 11.8);
    assert_closed(&m);
    // Two squares of 1 m2 sharing the side at x = 2: 60 - 2 = 58 m2 at 0.2 m is 11.6 m3.
    let pair = vec![
        (vec![(1., 1.), (1., 2.), (2., 2.), (2., 1.)], false),
        (vec![(2., 1.), (2., 2.), (3., 2.), (3., 1.)], false),
    ];
    let mut s = Step::new();
    let brep = plate(&mut s, &OUTER, &pair, 0.2);
    let m = mesh(&s.text, brep);
    assert_volume(&m, 11.6);
    assert_closed(&m);
    // A triangle of 1.5 m2 with a corner at the corner (0, 0) of the outline: 60 - 1.5 = 58.5 m2,
    // so 11.7 m3. Two squares of 1 m2 that meet only at the corner (2, 2): 58 m2, so 11.6 m3.
    let corner = vec![(vec![(0., 0.), (1., 2.), (2., 1.)], false)];
    let meet = vec![
        (vec![(1., 1.), (1., 2.), (2., 2.), (2., 1.)], false),
        (vec![(2., 2.), (2., 3.), (3., 3.), (3., 2.)], false),
    ];
    for (holes, want) in [(corner, 11.7), (meet, 11.6)] {
        let mut s = Step::new();
        let brep = plate(&mut s, &OUTER, &holes, 0.2);
        let m = mesh(&s.text, brep);
        assert_volume(&m, want);
        assert_closed(&m);
    }
}

#[test]
fn a_point_on_a_straight_side_stays_a_corner_of_the_extrusion() {
    // Plus, I and T profiles of 5 m2 each, with a corner in the middle of a straight side. Extruded
    // 2 m, each is 10 m3, and its sides meet its caps.
    let plus = [
        (1., 0.),
        (1.5, 0.),
        (2., 0.),
        (2., 1.),
        (3., 1.),
        (3., 1.5),
        (3., 2.),
        (2., 2.),
        (2., 3.),
        (1.5, 3.),
        (1., 3.),
        (1., 2.),
        (0., 2.),
        (0., 1.5),
        (0., 1.),
        (1., 1.),
    ];
    // Flanges of 3 x 0.5 m and a web of 1 x 2 m.
    let i_beam = [
        (0., 0.),
        (1.5, 0.),
        (3., 0.),
        (3., 0.5),
        (2., 0.5),
        (2., 2.5),
        (3., 2.5),
        (3., 3.),
        (1.5, 3.),
        (0., 3.),
        (0., 2.5),
        (1., 2.5),
        (1., 0.5),
        (0., 0.5),
    ];
    // A bar of 3 x 1 m on a stem of 1 x 2 m.
    let t_bar = [
        (1., 0.),
        (1.5, 0.),
        (2., 0.),
        (2., 2.),
        (3., 2.),
        (3., 2.5),
        (3., 3.),
        (0., 3.),
        (0., 2.),
        (1., 2.),
    ];
    for shape in [&plus[..], &i_beam[..], &t_bar[..]] {
        let mut s = Step::new();
        let profile = s.profile(shape);
        let d = s.z_axis();
        let solid = s.add(&format!("IFCEXTRUDEDAREASOLID(#{profile},$,#{d},2.)"));
        let m = mesh(&s.text, solid);
        assert_volume(&m, 10.0);
        assert_closed(&m);
        // The triangles are n - 2 in number, use every point (a point on a side must not be dropped),
        // and make up the 5 m2 of the profile.
        let pts: Vec<[f64; 2]> = shape.iter().map(|p| [p.0, p.1]).collect();
        let tris = triangulate_polygon(&pts);
        assert_eq!(tris.len(), pts.len() - 2);
        let used: HashSet<u32> = tris.iter().flatten().copied().collect();
        assert_eq!(used.len(), pts.len(), "a point on a side is not a corner");
        let area: f64 = tris
            .iter()
            .map(|t| area_of(&t.map(|k| pts[k as usize])))
            .sum();
        assert!((area - 5.0).abs() < 1e-9, "{area}");
    }
}

/// The six faces of the box from `lo` to `hi`, each turned outwards.
fn box_faces(s: &mut Step, lo: P3, hi: P3) -> Vec<u64> {
    let c =
        |i: usize, j: usize, k: usize| [[lo[0], hi[0]][i], [lo[1], hi[1]][j], [lo[2], hi[2]][k]];
    let quads = [
        (
            [c(0, 0, 0), c(1, 0, 0), c(1, 1, 0), c(0, 1, 0)],
            [0., 0., -1.],
        ),
        (
            [c(0, 0, 1), c(1, 0, 1), c(1, 1, 1), c(0, 1, 1)],
            [0., 0., 1.],
        ),
        (
            [c(0, 0, 0), c(0, 1, 0), c(0, 1, 1), c(0, 0, 1)],
            [-1., 0., 0.],
        ),
        (
            [c(1, 0, 0), c(1, 1, 0), c(1, 1, 1), c(1, 0, 1)],
            [1., 0., 0.],
        ),
        (
            [c(0, 0, 0), c(1, 0, 0), c(1, 0, 1), c(0, 0, 1)],
            [0., -1., 0.],
        ),
        (
            [c(0, 1, 0), c(1, 1, 0), c(1, 1, 1), c(0, 1, 1)],
            [0., 1., 0.],
        ),
    ];
    quads
        .iter()
        .map(|(q, out)| {
            let mut q = q.to_vec();
            if dot(cross(sub(q[1], q[0]), sub(q[2], q[0])), *out) < 0.0 {
                q.reverse();
            }
            s.face(&[(q, false)])
        })
        .collect()
}

#[test]
fn two_boxes_that_share_one_edge_are_cut_out_of_a_wall_as_one_opening() {
    // A = x -1..0, y -1..1, z 1..2 (2 m3) and B = x 0..1, y -1..1, z 2..2.5 (1 m3) share only the
    // edge at x = 0, z = 2. Alone they are 3 m3. In the wall (12 m3) they take 1 m3 of A and 0.5 m3
    // of B, so 10.5 m3 are left, and the wall keeps its bounds.
    let mut s = Step::new();
    let mut faces = box_faces(&mut s, [-1., -1., 1.], [0., 1., 2.]);
    faces.extend(box_faces(&mut s, [0., -1., 2.], [1., 1., 2.5]));
    let brep = s.brep(&faces);
    let alone = mesh(&s.text, brep);
    assert_volume(&alone, 3.0);
    assert_closed(&alone);
    let data = format!(
        "{WALL}{}#9000=IFCBOOLEANRESULT(.DIFFERENCE.,#11,#{brep});\n",
        s.text
    );
    let cut = mesh(&data, 9000);
    assert_volume(&cut, 10.5);
    assert_closed(&cut);
    let b = cut.aabb();
    let bounds = [
        (b.min[0], -2.0),
        (b.max[0], 2.0),
        (b.min[1], -0.5),
        (b.max[1], 0.5),
        (b.min[2], 0.0),
        (b.max[2], 3.0),
    ];
    assert!(
        bounds.iter().all(|(got, want)| (got - want).abs() < 1e-9),
        "{b:?}"
    );
}

/// A circle of radius 1 m in the xy plane, trimmed from parameter 0 to `t2` in the given sense.
fn trimmed_circle(s: &mut Step, t2: f64, sense: &str) -> u64 {
    let origin = s.point([0., 0., 0.]);
    let axis = s.add(&format!("IFCAXIS2PLACEMENT3D(#{origin},$,$)"));
    let circle = s.add(&format!("IFCCIRCLE(#{axis},1.)"));
    s.add(&format!("IFCTRIMMEDCURVE(#{circle},(IFCPARAMETERVALUE(0.)),(IFCPARAMETERVALUE({t2:?})),{sense},.PARAMETER.)"))
}

#[test]
fn a_trimmed_circle_from_zero_to_a_full_turn_is_a_full_circle_in_either_sense() {
    // The circle has 16 sides of 1 m radius: 16 / 2 * sin(2 pi / 16) = 8 sin(pi / 8) m2 of area.
    let area = 8.0 * (std::f64::consts::PI / 8.0).sin();
    for sense in [".T.", ".F."] {
        let mut s = Step::new();
        let curve = trimmed_circle(&mut s, 6.283185307180, sense);
        let profile = s.add(&format!("IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,#{curve})"));
        let d = s.z_axis();
        let solid = s.add(&format!("IFCEXTRUDEDAREASOLID(#{profile},$,#{d},1.)"));
        let m = mesh(&s.text, solid);
        assert_volume(&m, area);
        assert_closed(&m);
    }
}

#[test]
fn a_trimmed_circle_from_zero_to_a_milliradian_is_a_short_arc() {
    // The arc is 1e-3 m long near (1, 0). A disk of 0.01 m swept along it stays within x 0.98..1.02
    // and y -0.02..0.02; a full circle would reach x = -1.
    let mut s = Step::new();
    let arc = trimmed_circle(&mut s, 1e-3, ".T.");
    let sweep = s.add(&format!("IFCSWEPTDISKSOLID(#{arc},0.01,$,$,$)"));
    let b = mesh(&s.text, sweep).aabb();
    assert!(b.min[0] > 0.98 && b.max[0] < 1.02, "{b:?}");
    assert!(b.min[1] > -0.02 && b.max[1] < 0.02, "{b:?}");
}

#[test]
fn a_full_turn_swept_round_a_circle_reaches_both_sides_in_either_sense() {
    // The directrix reaches 1 m on each side and the disk adds 0.01 m: -1.01 to 1.01 both ways.
    for sense in [".T.", ".F."] {
        let mut s = Step::new();
        let curve = trimmed_circle(&mut s, 6.283185307180, sense);
        let sweep = s.add(&format!("IFCSWEPTDISKSOLID(#{curve},0.01,$,$,$)"));
        let b = mesh(&s.text, sweep).aabb();
        assert!(b.min[0] < -0.98 && b.max[0] > 0.98, "{b:?}");
        assert!(b.min[1] < -0.98 && b.max[1] > 0.98, "{b:?}");
    }
}

#[test]
fn a_tapered_extrusion_pairs_the_corners_of_its_ends_whatever_their_order() {
    // Base 1 x 1 m, top 0.5 x 0.5 m, 2 m high: h / 3 (A1 + A2 + sqrt(A1 A2)) = 2/3 (1 + 0.25 + 0.5)
    // = 7/6 m3, whichever corner the top starts from, whichever way it goes round, and whichever way
    // the base goes round.
    let base = [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)];
    let mut back = base;
    back.reverse();
    let tops = [
        [(-0.25, -0.25), (0.25, -0.25), (0.25, 0.25), (-0.25, 0.25)],
        [(0.25, 0.25), (-0.25, 0.25), (-0.25, -0.25), (0.25, -0.25)],
        [(0.25, 0.25), (0.25, -0.25), (-0.25, -0.25), (-0.25, 0.25)],
        [(0.25, -0.25), (-0.25, -0.25), (-0.25, 0.25), (0.25, 0.25)],
    ];
    for top in tops {
        for corners in [&base[..], &back[..]] {
            let mut s = Step::new();
            let a = s.profile(corners);
            let b = s.profile(&top);
            let d = s.z_axis();
            let solid = s.add(&format!("IFCEXTRUDEDAREASOLIDTAPERED(#{a},$,#{d},2.,#{b})"));
            let m = mesh(&s.text, solid);
            assert_volume(&m, 7.0 / 6.0);
            assert_closed(&m);
        }
    }
}

#[test]
fn a_derived_profile_scales_each_axis_by_its_own_factor() {
    // A 2 x 1 m rectangle, scaled by 2 along x and by Scale2 = 3 along y: 4 x 3 m, which extruded
    // 1.5 m is 18 m3. With $ for Scale2 the factor along y is 2: 4 x 2 m, so 12 m3.
    for (scale2, y, volume) in [("3.", 3.0, 18.0), ("$", 2.0, 12.0)] {
        let mut s = Step::new();
        let rect = s.add("IFCRECTANGLEPROFILEDEF(.AREA.,$,$,2.,1.)");
        let op = s.add(&format!(
            "IFCCARTESIANTRANSFORMATIONOPERATOR2DNONUNIFORM($,$,$,2.,{scale2})"
        ));
        let derived = s.add(&format!("IFCDERIVEDPROFILEDEF(.AREA.,$,#{rect},#{op},$)"));
        let d = s.z_axis();
        let solid = s.add(&format!("IFCEXTRUDEDAREASOLID(#{derived},$,#{d},1.5)"));
        let m = mesh(&s.text, solid);
        assert_volume(&m, volume);
        let size = m.aabb().size();
        assert!(
            (size[0] - 4.0).abs() < 1e-9 && (size[1] - y).abs() < 1e-9,
            "{size:?}"
        );
    }
}

#[test]
fn a_reference_direction_too_short_to_divide_by_gives_finite_coordinates() {
    // The x direction (1e-320, 0, 0) is too short to divide by, so x is taken perpendicular to z:
    // x = (0, 1, 0) and y = (-1, 0, 0). The 4 x 1 m rectangle then spans 4 m in y and 1 m in x,
    // and extruded 3 m it is x from -0.5 to 0.5, y from -2 to 2, z from 0 to 3: 12 m3.
    let mut s = Step::new();
    let origin = s.point([0., 0., 0.]);
    let rd = s.add("IFCDIRECTION((1.0E-320,0.,0.))");
    let axis = s.add(&format!("IFCAXIS2PLACEMENT3D(#{origin},$,#{rd})"));
    let profile = s.profile(&[(-2., -0.5), (2., -0.5), (2., 0.5), (-2., 0.5)]);
    let d = s.z_axis();
    let solid = s.add(&format!("IFCEXTRUDEDAREASOLID(#{profile},#{axis},#{d},3.)"));
    let m = mesh(&s.text, solid);
    assert!(m.positions.iter().flatten().all(|x| x.is_finite()));
    let b = m.aabb();
    let want = [(-0.5, 0.5), (-2., 2.), (0., 3.)];
    for (k, (lo, hi)) in want.into_iter().enumerate() {
        assert!(
            (b.min[k] - lo).abs() < 1e-9 && (b.max[k] - hi).abs() < 1e-9,
            "axis {k}: {b:?}"
        );
    }
    assert_volume(&m, 12.0);
    assert_closed(&m);
}
