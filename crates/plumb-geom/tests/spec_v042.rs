//! Acceptance suite for contract v0.4.2 in plumb-geom: closed and 2D sweep directrices (directrix), numerics of length, normalize and degenerate frames (numerics).
//! Each item is one module. Tests named guard_* pin behaviour that must not change; every
//! other test fails on v0.4.1 and passes once v0.4.2 is implemented.

mod directrix {
    //! Contract v0.4.2 (docs/ARCHITECTURE.md): a directrix keeps a last point equal to its first
    //! and sweeps its closing segment (Joining, "Curves (v0.3)"; the IFCSWEPTDISKSOLID and
    //! IFCFIXEDREFERENCESWEPTAREASOLID bullets); a profile still drops it; 2D directrix points
    //! are accepted with z = 0.
    //!
    //! Expected values follow the v0.4.1 frame formula that the contract keeps: for a segment
    //! from `a` to `b`, `z = normalize(b - a)`, `x = normalize(F - dot(F, z) z)`, `y = cross(z, x)`,
    //! and the profile point (u, v) goes to `a + u x + v y` and `b + u x + v y`.

    use plumb_geom::{item_mesh, profile_polygon, GeomOptions, Mesh};
    use plumb_step::{EntityId, StepFile};
    use std::collections::HashMap;
    use std::f64::consts::PI;

    const TOL: f64 = 1e-9;

    type V3 = [f64; 3];

    const UP: V3 = [0.0, 0.0, 1.0];

    /// Rectangle frame A, B, C, D: segments of length 4, 3 and 4 (11 m in total).
    const FRAME_OPEN: [V3; 4] = [
        [0.0, 0.0, 0.0],
        [4.0, 0.0, 0.0],
        [4.0, 3.0, 0.0],
        [0.0, 3.0, 0.0],
    ];

    /// The same frame closed by repeating A: segments of length 4, 3, 4 and 3 (14 m in total).
    const FRAME_CLOSED: [V3; 5] = [
        [0.0, 0.0, 0.0],
        [4.0, 0.0, 0.0],
        [4.0, 3.0, 0.0],
        [0.0, 3.0, 0.0],
        [0.0, 0.0, 0.0],
    ];

    fn file(body: &str) -> StepFile {
        let text = format!(
            "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\n\
             FILE_NAME('','',(''),(''),'','','');\nFILE_SCHEMA(('IFC4'));\nENDSEC;\n\
             DATA;\n{body}\nENDSEC;\nEND-ISO-10303-21;\n"
        );
        StepFile::parse(text.as_bytes()).expect("fixture parses")
    }

    fn opts() -> GeomOptions {
        GeomOptions::default()
    }

    fn sub(a: V3, b: V3) -> V3 {
        [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
    }

    fn dot(a: V3, b: V3) -> f64 {
        a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
    }

    fn cross(a: V3, b: V3) -> V3 {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    }

    fn norm(a: V3) -> V3 {
        let l = dot(a, a).sqrt();
        [a[0] / l, a[1] / l, a[2] / l]
    }

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() <= TOL * (1.0 + a.abs().max(b.abs()))
    }

    fn close3(a: V3, b: V3) -> bool {
        (0..3).all(|k| close(a[k], b[k]))
    }

    /// The corners of one segment's two rings (at `a` and at `b`), by the frame formula.
    fn segment_corners(a: V3, b: V3, f: V3, profile: &[[f64; 2]]) -> Vec<V3> {
        let z = norm(sub(b, a));
        let fz = dot(f, z);
        let x = norm(sub(f, [z[0] * fz, z[1] * fz, z[2] * fz]));
        let y = cross(z, x);
        let mut out = Vec::new();
        for c in [a, b] {
            for p in profile {
                out.push([
                    c[0] + p[0] * x[0] + p[1] * y[0],
                    c[1] + p[0] * x[1] + p[1] * y[1],
                    c[2] + p[0] * x[2] + p[1] * y[2],
                ]);
            }
        }
        out
    }

    /// The corners of every segment of the polyline `points`, consecutive points paired.
    fn corners_of(points: &[V3], f: V3, profile: &[[f64; 2]]) -> Vec<V3> {
        points
            .windows(2)
            .flat_map(|w| segment_corners(w[0], w[1], f, profile))
            .collect()
    }

    /// Corners of a centred XDim x YDim rectangle profile, counter-clockwise.
    fn rect(xdim: f64, ydim: f64) -> Vec<[f64; 2]> {
        let (u, v) = (xdim / 2.0, ydim / 2.0);
        vec![[-u, -v], [u, -v], [u, v], [-u, v]]
    }

    /// Every vertex is one of the expected points and every expected point is a vertex.
    fn assert_vertex_set(mesh: &Mesh, expected: &[V3]) {
        assert!(
            !mesh.positions.is_empty(),
            "the mesh has {} vertices, expected {} corners",
            mesh.positions.len(),
            expected.len()
        );
        for p in &mesh.positions {
            assert!(
                expected.iter().any(|q| close3(*p, *q)),
                "unexpected vertex {p:?}; the expected corners are {expected:?}"
            );
        }
        for q in expected {
            assert!(
                mesh.positions.iter().any(|p| close3(*p, *q)),
                "missing corner {q:?}; the mesh vertices are {:?}",
                mesh.positions
            );
        }
    }

    /// Every directed edge is matched by exactly one opposite edge, so each prism is closed.
    fn assert_closed(mesh: &Mesh) {
        let mut edges: HashMap<(u32, u32), i32> = HashMap::new();
        for t in &mesh.triangles {
            for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                *edges.entry((a, b)).or_insert(0) += 1;
            }
        }
        for (&(a, b), &n) in &edges {
            assert_eq!(n, 1, "directed edge {a}->{b} is used {n} times");
            let opposite = edges.get(&(b, a)).copied().unwrap_or(0);
            assert_eq!(
                opposite, 1,
                "directed edge {a}->{b} has {opposite} opposite edges, expected 1"
            );
        }
    }

    fn assert_bounds(mesh: &Mesh, min: V3, max: V3) {
        let b = mesh.aabb();
        assert!(
            close3(b.min, min) && close3(b.max, max),
            "bounds {:?}..{:?}, expected {min:?}..{max:?}",
            b.min,
            b.max
        );
    }

    fn assert_volume(mesh: &Mesh, expected: f64, what: &str) {
        assert!(
            close(mesh.signed_volume(), expected),
            "{what}: signed volume {}, expected {expected}",
            mesh.signed_volume()
        );
    }

    /// IFCPOLYLINE #29 through the 3D `points` (#30, #31, ...), in the file's text form.
    fn polyline3(points: &[V3]) -> String {
        let mut s = String::new();
        let mut refs = Vec::new();
        for (i, p) in points.iter().enumerate() {
            let id = 30 + i;
            s += &format!(
                "#{id}=IFCCARTESIANPOINT(({:?},{:?},{:?}));\n",
                p[0], p[1], p[2]
            );
            refs.push(format!("#{id}"));
        }
        s += &format!("#29=IFCPOLYLINE(({}));", refs.join(","));
        s
    }

    /// IFCPOLYLINE #29 through the 2D `points` (#30, #31, ...): each point has two values.
    fn polyline2(points: &[[f64; 2]]) -> String {
        let mut s = String::new();
        let mut refs = Vec::new();
        for (i, p) in points.iter().enumerate() {
            let id = 30 + i;
            s += &format!("#{id}=IFCCARTESIANPOINT(({:?},{:?}));\n", p[0], p[1]);
            refs.push(format!("#{id}"));
        }
        s += &format!("#29=IFCPOLYLINE(({}));", refs.join(","));
        s
    }

    /// The rectangle profile #13 (centred, XDim x YDim), the FixedReference #17, the entities
    /// of `extra` (which define `directrix`), and the solid #18 with `position` and the two
    /// parameters as given.
    fn solid(
        extra: &str,
        xdim: f64,
        ydim: f64,
        position: &str,
        directrix: EntityId,
        fixed: V3,
        params: &str,
    ) -> String {
        format!(
            "#10=IFCCARTESIANPOINT((0.,0.));\n#11=IFCDIRECTION((1.,0.));\n\
#12=IFCAXIS2PLACEMENT2D(#10,#11);\n#13=IFCRECTANGLEPROFILEDEF(.AREA.,$,#12,{xdim:?},{ydim:?});\n\
#17=IFCDIRECTION(({:?},{:?},{:?}));\n{extra}\n\
#18=IFCFIXEDREFERENCESWEPTAREASOLID(#13,{position},#{directrix},{params},#17);",
            fixed[0], fixed[1], fixed[2]
        )
    }

    /// Item #18 of `body`, meshed with the default options.
    fn mesh_of(body: &str) -> Mesh {
        item_mesh(&file(body), 18, &opts()).expect("the swept solid meshes")
    }

    /// Shoelace area of a closed 2D polygon (positive when counter-clockwise).
    fn shoelace(p: &[[f64; 2]]) -> f64 {
        let n = p.len();
        (0..n)
            .map(|i| {
                let (a, b) = (p[i], p[(i + 1) % n]);
                a[0] * b[1] - b[0] * a[1]
            })
            .sum::<f64>()
            / 2.0
    }

    // ---------------------------------------------------------------------------------------
    // D1: a closed directrix keeps its closing point and sweeps its closing segment.
    // Each of the five tests below FAILS on v0.4.1 (curve.rs:84-86 drops the closing point).
    // ---------------------------------------------------------------------------------------

    #[test]
    fn closed_polyline_directrix_sweeps_its_closing_segment() {
        // Four prisms of total length 4 + 3 + 4 + 3 = 14 m, 0.2 x 0.2 profile: volume 0.04 * 14
        // = 0.56, 4 * 12 = 48 triangles, and the corner D -> A (x = -0.1) is present.
        // v0.4.1 pops the closing point, sweeps 3 segments (length 11, volume 0.44, 36 triangles)
        // and has no vertex at x = -0.1.
        let body = solid(&polyline3(&FRAME_CLOSED), 0.2, 0.2, "$", 29, UP, "$,$");
        let mesh = mesh_of(&body);
        assert_eq!(
            mesh.triangles.len(),
            48,
            "triangle count (4 prisms of 12 triangles expected), got {}",
            mesh.triangles.len()
        );
        assert_volume(
            &mesh,
            0.04 * 14.0,
            "closed IFCPOLYLINE under FixedReference",
        );
        assert_bounds(&mesh, [-0.1, -0.1, -0.1], [4.1, 3.1, 0.1]);
        assert_vertex_set(&mesh, &corners_of(&FRAME_CLOSED, UP, &rect(0.2, 0.2)));
        assert_closed(&mesh);
    }

    #[test]
    fn closed_polyline_swept_disk_sweeps_its_closing_segment() {
        // IFCSWEPTDISKSOLID with radius 0.1 and the default 16 sides: each prism has the regular
        // 16-gon area A = n/2 r^2 sin(2 pi/n) = 8 * 0.01 * sin(pi/8) and length L, so the four
        // prisms of the closed frame give 14 A (0.4286054442489006). v0.4.1 sweeps 11 m (11 A =
        // about 0.33676) and fails here.
        let body = format!(
            "{}\n#18=IFCSWEPTDISKSOLID(#29,0.1,$,$,$);",
            polyline3(&FRAME_CLOSED)
        );
        let mesh = mesh_of(&body);
        let n = 16.0_f64;
        let area = n / 2.0 * 0.1 * 0.1 * (2.0 * PI / n).sin();
        assert_eq!(
            mesh.triangles.len(),
            4 * 60,
            "triangle count (4 prisms of 60 triangles expected: 16 sides, 14 cap triangles each), got {}",
            mesh.triangles.len()
        );
        assert_volume(
            &mesh,
            14.0 * area,
            "closed IFCPOLYLINE under IFCSWEPTDISKSOLID",
        );
        assert_closed(&mesh);
    }

    #[test]
    fn closed_composite_curve_directrix_sweeps_its_closing_segment() {
        // Contract Joining (v0.4.2): "for a directrix, or any other curve (IFCCOMPOSITECURVE
        // included)", the closing point is kept. The composite has one closed polyline piece,
        // so the closing point must survive the polyline and the composite: volume 0.56.
        // v0.4.1 drops it at polyline level (curve.rs:84-86) and gives 0.44.
        let extra = format!(
            "{}\n#40=IFCCOMPOSITECURVESEGMENT(.CONTINUOUS.,.T.,#29);\n#41=IFCCOMPOSITECURVE((#40),.F.);",
            polyline3(&FRAME_CLOSED)
        );
        let body = solid(&extra, 0.2, 0.2, "$", 41, UP, "$,$");
        let mesh = mesh_of(&body);
        assert_volume(
            &mesh,
            0.04 * 14.0,
            "closed IFCCOMPOSITECURVE of one closed polyline under FixedReference",
        );
        assert_bounds(&mesh, [-0.1, -0.1, -0.1], [4.1, 3.1, 0.1]);
        assert_vertex_set(&mesh, &corners_of(&FRAME_CLOSED, UP, &rect(0.2, 0.2)));
    }

    #[test]
    fn closed_2d_polyline_directrix_sweeps_its_closing_segment_at_z_zero() {
        // D1 and D2 together: a closed directrix of 2D points keeps its closing segment, and its
        // points have z = 0 (contract: "2D points allowed, z = 0; v0.4.2"). v0.4.1 gives bounds
        // min x 0.0 (3 sides) and volume 0.44.
        let pts2 = [[0.0, 0.0], [4.0, 0.0], [4.0, 3.0], [0.0, 3.0], [0.0, 0.0]];
        let body = solid(&polyline2(&pts2), 0.2, 0.2, "$", 29, UP, "$,$");
        let mesh = mesh_of(&body);
        assert_bounds(&mesh, [-0.1, -0.1, -0.1], [4.1, 3.1, 0.1]);
        assert_volume(
            &mesh,
            0.04 * 14.0,
            "closed 2D IFCPOLYLINE under FixedReference",
        );
    }

    #[test]
    fn closing_point_within_merge_tolerance_still_closes_the_loop() {
        // Joining (v0.4.2): a last point within 1e-9 m of the first is kept as a point, and the
        // segment from the previous point to it is swept, so the loop closes: four prisms of
        // total length 14 m, volume 0.56 (to 1e-8). The closing point is at (1e-10, 0, 0).
        // v0.4.1 pops it (same_point, curve.rs:84-86), leaving three prisms (36 triangles, 0.44).
        let extra = "#30=IFCCARTESIANPOINT((0.0,0.0,0.0));\n\
#31=IFCCARTESIANPOINT((4.0,0.0,0.0));\n#32=IFCCARTESIANPOINT((4.0,3.0,0.0));\n\
#33=IFCCARTESIANPOINT((0.0,3.0,0.0));\n#34=IFCCARTESIANPOINT((0.0000000001,0.0,0.0));\n\
#29=IFCPOLYLINE((#30,#31,#32,#33,#34));";
        let body = solid(extra, 0.2, 0.2, "$", 29, UP, "$,$");
        let mesh = mesh_of(&body);
        assert_eq!(
            mesh.triangles.len(),
            48,
            "triangle count (4 prisms of 12 triangles expected), got {}",
            mesh.triangles.len()
        );
        let v = mesh.signed_volume();
        assert!(
            (v - 0.56).abs() <= 1e-8,
            "signed volume {v} with a closing point 1e-10 m from the first; expected 0.56"
        );
    }

    // ---------------------------------------------------------------------------------------
    // Guards: behaviour that v0.4.2 must not change. Each passes on v0.4.1.
    // ---------------------------------------------------------------------------------------

    #[test]
    fn guard_open_polyline_directrix_still_sweeps_three_sides() {
        // An open directrix (A, B, C, D) has 3 segments: 36 triangles, volume 0.04 * 11 = 0.44.
        let body = solid(&polyline3(&FRAME_OPEN), 0.2, 0.2, "$", 29, UP, "$,$");
        let mesh = mesh_of(&body);
        assert_eq!(
            mesh.triangles.len(),
            36,
            "triangle count (3 prisms of 12 triangles expected), got {}",
            mesh.triangles.len()
        );
        assert_volume(&mesh, 0.04 * 11.0, "open IFCPOLYLINE under FixedReference");
        assert_bounds(&mesh, [0.0, -0.1, -0.1], [4.1, 3.1, 0.1]);
        assert_vertex_set(&mesh, &corners_of(&FRAME_OPEN, UP, &rect(0.2, 0.2)));
    }

    #[test]
    fn guard_closed_indexed_poly_curve_directrix_keeps_its_closing_segment() {
        // IFCINDEXEDPOLYCURVE with `$` segments already keeps its closing point (v0.4.1 bounds
        // min x -0.1); v0.4.2 makes IFCPOLYLINE agree with it. Four prisms, volume 0.56.
        let extra = "#30=IFCCARTESIANPOINTLIST3D(((0.0,0.0,0.0),(4.0,0.0,0.0),(4.0,3.0,0.0),\
(0.0,3.0,0.0),(0.0,0.0,0.0)));\n#29=IFCINDEXEDPOLYCURVE(#30,$,.F.);";
        let body = solid(extra, 0.2, 0.2, "$", 29, UP, "$,$");
        let mesh = mesh_of(&body);
        assert_volume(
            &mesh,
            0.04 * 14.0,
            "closed IFCINDEXEDPOLYCURVE under FixedReference",
        );
        assert_bounds(&mesh, [-0.1, -0.1, -0.1], [4.1, 3.1, 0.1]);
        assert_vertex_set(&mesh, &corners_of(&FRAME_CLOSED, UP, &rect(0.2, 0.2)));
        // The same counts and closed prisms the closed IFCPOLYLINE tests above expect.
        assert_eq!(
            mesh.triangles.len(),
            48,
            "triangle count (4 prisms of 12 triangles expected), got {}",
            mesh.triangles.len()
        );
        assert_closed(&mesh);
    }

    #[test]
    fn guard_closed_indexed_poly_curve_swept_disk_has_four_closed_prisms() {
        // The swept-disk counterpart of the guard above (the indexed curve keeps its closing point
        // on v0.4.1): four prisms of 60 triangles each and volume 14 A, the values the closed
        // IFCPOLYLINE swept-disk test expects once IFCPOLYLINE keeps its closing point too.
        let body = "#30=IFCCARTESIANPOINTLIST3D(((0.0,0.0,0.0),(4.0,0.0,0.0),(4.0,3.0,0.0),\
(0.0,3.0,0.0),(0.0,0.0,0.0)));\n#29=IFCINDEXEDPOLYCURVE(#30,$,.F.);\n\
#18=IFCSWEPTDISKSOLID(#29,0.1,$,$,$);";
        let mesh = mesh_of(body);
        let n = 16.0_f64;
        let area = n / 2.0 * 0.1 * 0.1 * (2.0 * PI / n).sin();
        assert_eq!(
            mesh.triangles.len(),
            4 * 60,
            "triangle count (4 prisms of 60 triangles expected), got {}",
            mesh.triangles.len()
        );
        assert_volume(
            &mesh,
            14.0 * area,
            "closed IFCINDEXEDPOLYCURVE under IFCSWEPTDISKSOLID",
        );
        assert_closed(&mesh);
    }

    #[test]
    fn guard_closed_polyline_profile_keeps_four_vertices_and_its_area() {
        // A profile outline drops its repeated closing point (clean_outline, profile.rs:204-215):
        // the unit square from the closed IFCPOLYLINE (0,0),(1,0),(1,1),(0,1),(0,0) has 4 vertices
        // and area 1.
        let body = "#1=IFCCARTESIANPOINT((0.,0.));\n#2=IFCCARTESIANPOINT((1.,0.));\n\
#3=IFCCARTESIANPOINT((1.,1.));\n#4=IFCCARTESIANPOINT((0.,1.));\n\
#5=IFCPOLYLINE((#1,#2,#3,#4,#1));\n#6=IFCARBITRARYCLOSEDPROFILEDEF(.AREA.,$,#5);";
        let poly = profile_polygon(&file(body), 6, &opts()).expect("profile");
        assert_eq!(
            poly.len(),
            4,
            "profile vertex count, expected 4 after the closing repeat is dropped; got {poly:?}"
        );
        let area = shoelace(&poly);
        assert!(
            (area - 1.0).abs() <= TOL,
            "profile area {area}, expected 1.0"
        );
    }

    #[test]
    fn guard_open_2d_directrix_sweeps_exactly_like_its_3d_form() {
        // D2 (accept 2D points, z = 0): the open 2D frame gives the same mesh as the 3D frame
        // with z = 0 (same vertices in the same order, same triangles), 11 m of prisms.
        let pts2 = [[0.0, 0.0], [4.0, 0.0], [4.0, 3.0], [0.0, 3.0]];
        let m2 = mesh_of(&solid(&polyline2(&pts2), 0.2, 0.2, "$", 29, UP, "$,$"));
        let m3 = mesh_of(&solid(
            &polyline3(&FRAME_OPEN),
            0.2,
            0.2,
            "$",
            29,
            UP,
            "$,$",
        ));
        assert_eq!(
            m2.triangles.len(),
            m3.triangles.len(),
            "2D triangle count {} differs from 3D count {}",
            m2.triangles.len(),
            m3.triangles.len()
        );
        assert_eq!(
            m2.positions.len(),
            m3.positions.len(),
            "2D vertex count {} differs from 3D count {}",
            m2.positions.len(),
            m3.positions.len()
        );
        for (p, q) in m2.positions.iter().zip(&m3.positions) {
            assert!(
                close3(*p, *q),
                "2D vertex {p:?} differs from its 3D form {q:?}"
            );
        }
        assert!(
            m2.triangles == m3.triangles,
            "2D triangles {:?} differ from the 3D triangles {:?}",
            m2.triangles,
            m3.triangles
        );
        assert_bounds(&m2, [0.0, -0.1, -0.1], [4.1, 3.1, 0.1]);
    }
}

mod numerics {
    //! Acceptance tests for contract v0.4.2 in plumb-geom: the degeneracy rule and the exact
    //! perpendicular of a reference direction (IFCAXIS2PLACEMENT3D and the FixedReference of
    //! IFCFIXEDREFERENCESWEPTAREASOLID, docs/ARCHITECTURE.md:489, 523, 543). The rule is the one
    //! plumb-geom/src/place.rs already implements, so every test here is a guard: it passes on the
    //! current code and must keep passing. The M2 change is documentation only.

    use plumb_geom::{item_mesh, GeomOptions, Mesh};
    use plumb_step::StepFile;

    fn file(body: &str) -> StepFile {
        let text = format!(
            "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\n\
             FILE_NAME('','',(''),(''),'','','');\nFILE_SCHEMA(('IFC4'));\nENDSEC;\n\
             DATA;\n{body}\nENDSEC;\nEND-ISO-10303-21;\n"
        );
        StepFile::parse(text.as_bytes()).expect("fixture parses")
    }

    /// IFCPOLYLINE #29 through the points #30, #31, ... (the same shape as spec_v041.rs).
    fn polyline(points: &[[f64; 3]]) -> String {
        let mut s = String::new();
        let mut refs = Vec::new();
        for (i, p) in points.iter().enumerate() {
            let id = 30 + i;
            s += &format!(
                "#{id}=IFCCARTESIANPOINT(({:?},{:?},{:?}));\n",
                p[0], p[1], p[2]
            );
            refs.push(format!("#{id}"));
        }
        s += &format!("#29=IFCPOLYLINE(({}));", refs.join(","));
        s
    }

    /// A 0.2 x 0.1 rectangle profile (#13, centred on its own origin) swept along the directrix
    /// (0,0,0) to `end`, with the Position `position` (`$` or a reference such as `#43`), the
    /// FixedReference `fixed` (a STEP tuple such as `(1.E-13,0.,1.)`) and the extra entities
    /// `extra` (each line ends with a newline).
    fn sweep(end: [f64; 3], position: &str, fixed: &str, extra: &str) -> String {
        let pl = polyline(&[[0.0, 0.0, 0.0], end]);
        format!(
            "{extra}{pl}\n#10=IFCCARTESIANPOINT((0.,0.));\n#11=IFCDIRECTION((1.,0.));\n\
#12=IFCAXIS2PLACEMENT2D(#10,#11);\n#13=IFCRECTANGLEPROFILEDEF(.AREA.,$,#12,0.2,0.1);\n\
#17=IFCDIRECTION({fixed});\n#18=IFCFIXEDREFERENCESWEPTAREASOLID(#13,{position},#29,$,$,#17);"
        )
    }

    fn swept(end: [f64; 3], position: &str, fixed: &str, extra: &str) -> Mesh {
        let body = sweep(end, position, fixed, extra);
        item_mesh(&file(&body), 18, &GeomOptions::default()).expect("the swept solid builds")
    }

    /// A 0.2 x 0.1 rectangle profile #13 extruded 2 m along +z (solid #25) with the Position
    /// IFCAXIS2PLACEMENT3D #23 (origin, Axis +z, RefDirection `ref_dir` as a STEP literal).
    fn extruded_body(ref_dir: &str) -> String {
        format!(
            "#10=IFCCARTESIANPOINT((0.,0.));\n#11=IFCDIRECTION((1.,0.));\n\
#12=IFCAXIS2PLACEMENT2D(#10,#11);\n#13=IFCRECTANGLEPROFILEDEF(.AREA.,$,#12,0.2,0.1);\n\
#20=IFCCARTESIANPOINT((0.,0.,0.));\n#21=IFCDIRECTION((0.,0.,1.));\n\
#22=IFCDIRECTION(({ref_dir}));\n#23=IFCAXIS2PLACEMENT3D(#20,#21,#22);\n\
#24=IFCDIRECTION((0.,0.,1.));\n#25=IFCEXTRUDEDAREASOLID(#13,#23,#24,2.);"
        )
    }

    fn extruded(ref_dir: &str) -> Mesh {
        item_mesh(&file(&extruded_body(ref_dir)), 25, &GeomOptions::default()).expect("extruded")
    }

    /// Every vertex lies within `min`..`max` and the extremes reach both bounds (1e-9).
    fn assert_bounds(mesh: &Mesh, min: [f64; 3], max: [f64; 3]) {
        let b = mesh.aabb();
        for k in 0..3 {
            assert!(
                (b.min[k] - min[k]).abs() <= 1e-9 && (b.max[k] - max[k]).abs() <= 1e-9,
                "axis {k}: bounds {:?}..{:?}, expected {min:?}..{max:?}",
                b.min,
                b.max
            );
        }
    }

    // Contract (docs/ARCHITECTURE.md:523, v0.4.2, IFCFIXEDREFERENCESWEPTAREASOLID): "if that is
    // degenerate, any unit vector perpendicular to z; v0.4.2: degenerate and perpendicular by the
    // rule of IFCAXIS2PLACEMENT3D, so `F = (1e-13, 0, 1)` on a z-directed segment is degenerate and
    // gives `x = (0, 1, 0)`".
    //
    // GUARD. F = (1e-13, 0, 1) on the segment (0,0,0)..(0,0,2): the perpendicular part of F is
    // (1e-13, 0, 0), and 1e-13 <= 1e-12 * |F|, so x = perpendicular(z) = (0, 1, 0) and y = (-1, 0, 0).
    // The profile point (u, v) goes to (-v, u, t) with u in +-0.1 (XDim 0.2) and v in +-0.05.
    #[test]
    fn guard_fixed_reference_one_e_minus_13_tilt_takes_the_perpendicular_fallback() {
        let mesh = swept([0.0, 0.0, 2.0], "$", "(1.E-13,0.,1.)", "");
        assert_bounds(&mesh, [-0.05, -0.1, 0.0], [0.05, 0.1, 2.0]);
    }

    // Contract (docs/ARCHITECTURE.md:543, Numerics checklist): "`frame` with the FixedReference
    // (1e-13, 0, 1) on a z-directed segment takes the perpendicular (0, 1, 0), and with (1e-11, 0, 1)
    // it uses the FixedReference."
    //
    // GUARD. F = (1e-11, 0, 1) is above the threshold (1e-11 > 1e-12 * |F|): x = (1, 0, 0) and
    // y = (0, 1, 0), so the profile's 0.2 side runs along x: x in +-0.1, y in +-0.05.
    #[test]
    fn guard_fixed_reference_tilt_above_the_threshold_is_used() {
        let mesh = swept([0.0, 0.0, 2.0], "$", "(1.E-11,0.,1.)", "");
        assert_bounds(&mesh, [-0.1, -0.05, 0.0], [0.1, 0.05, 2.0]);
    }

    // Contract (docs/ARCHITECTURE.md:489, IFCAXIS2PLACEMENT3D): "degenerate means
    // `|x0 - dot(x0, z) * z| <= 1e-12 * |x0|`". The threshold is relative to the reference length.
    // GUARD. F = (5e-10, 0, 1000): the perpendicular part is (5e-10, 0, 0) and 5e-10 <= 1e-12 * 1000
    // = 1e-9, so the fallback x = (0, 1, 0) is used. An absolute threshold of 1e-12 would use F.
    #[test]
    fn guard_fixed_reference_threshold_is_relative_to_the_reference_length() {
        let mesh = swept([0.0, 0.0, 2.0], "$", "(5.E-10,0.,1000.)", "");
        assert_bounds(&mesh, [-0.05, -0.1, 0.0], [0.05, 0.1, 2.0]);
    }

    // GUARD. F = (1e-8, 0, 1000): the perpendicular part (1e-8, 0, 0) is above 1e-12 * 1000 = 1e-9,
    // so F is used: x = (1, 0, 0), y = (0, 1, 0).
    #[test]
    fn guard_fixed_reference_above_the_relative_threshold_is_used() {
        let mesh = swept([0.0, 0.0, 2.0], "$", "(1.E-8,0.,1000.)", "");
        assert_bounds(&mesh, [-0.1, -0.05, 0.0], [0.1, 0.05, 2.0]);
    }

    // Contract (docs/ARCHITECTURE.md:489, IFCAXIS2PLACEMENT3D): "the perpendicular is then
    // `normalize(cross(z, e_k))`, where `k` is the index of the smallest `|z_k|` (the first such `k`
    // on a tie) and `e_k` is the k-th unit axis".
    // GUARD. The segment (0,0,0)..(2,0,0) has z = (1, 0, 0). F = (1e-13, 0, 0) is degenerate, and
    // |z_1| = |z_2| = 0 is a tie, so k = 1, e = (0, 1, 0), x = normalize(cross(z, e)) = (0, 0, 1) and
    // y = (0, -1, 0). The profile point (u, v) goes to (t, -v, u): x in 0..2, y in +-0.05, z in +-0.1.
    #[test]
    fn guard_fixed_reference_perpendicular_on_a_tie_takes_the_first_index() {
        let mesh = swept([2.0, 0.0, 0.0], "$", "(1.E-13,0.,0.)", "");
        assert_bounds(&mesh, [0.0, -0.05, -0.1], [2.0, 0.05, 0.1]);
    }

    // Contract (docs/ARCHITECTURE.md:489, IFCAXIS2PLACEMENT3D): the same tie rule when the reference
    // is exactly parallel to the segment. GUARD. The segment (0,0,0)..(3,0,0) has z = (1, 0, 0) and
    // F = (1, 0, 0) is parallel to it, so the perpendicular part is zero and the fallback runs: the
    // first smallest |z_k| is k = 1, e = (0, 1, 0), x = (0, 0, 1), y = (0, -1, 0). The profile point
    // (u, v) goes to (t, -v, u): x in 0..3, y in +-0.05, z in +-0.1. Taking k = 2 would give a
    // different box.
    #[test]
    fn guard_fixed_reference_parallel_to_an_x_segment_breaks_the_tie_on_the_first_axis() {
        let mesh = swept([3.0, 0.0, 0.0], "$", "(1.,0.,0.)", "");
        assert_bounds(&mesh, [0.0, -0.05, -0.1], [3.0, 0.05, 0.1]);
    }

    // Contract (docs/ARCHITECTURE.md:489, IFCAXIS2PLACEMENT3D, Position path): a Position whose
    // RefDirection (1e-13, 0, 1) is degenerate against the Axis +z gets X = (0, 1, 0) and
    // Y = (-1, 0, 0). The sweep itself uses F = (1, 0, 0), so local (lx, ly, lz) maps to world
    // (-ly, lx, lz): x in +-0.05, y in +-0.1, z in 0..2.
    #[test]
    fn guard_axis2_placement_3d_degenerate_ref_takes_the_perpendicular_fallback() {
        let extra = "#40=IFCCARTESIANPOINT((0.,0.,0.));\n#41=IFCDIRECTION((0.,0.,1.));\n\
#42=IFCDIRECTION((1.E-13,0.,1.));\n#43=IFCAXIS2PLACEMENT3D(#40,#41,#42);\n";
        let mesh = swept([0.0, 0.0, 2.0], "#43", "(1.,0.,0.)", extra);
        assert_bounds(&mesh, [-0.05, -0.1, 0.0], [0.05, 0.1, 2.0]);
    }

    // GUARD. Position axis z = (0, 0, 1) with RefDirection (1e-11, 0, 1), above the threshold:
    // X = (1, 0, 0), Y = (0, 1, 0), so Position is the identity and the sweep keeps its bounds:
    // x in +-0.1, y in +-0.05, z in 0..2.
    #[test]
    fn guard_axis2_placement_3d_ref_above_the_threshold_is_used() {
        let extra = "#40=IFCCARTESIANPOINT((0.,0.,0.));\n#41=IFCDIRECTION((0.,0.,1.));\n\
#42=IFCDIRECTION((1.E-11,0.,1.));\n#43=IFCAXIS2PLACEMENT3D(#40,#41,#42);\n";
        let mesh = swept([0.0, 0.0, 2.0], "#43", "(1.,0.,0.)", extra);
        assert_bounds(&mesh, [-0.1, -0.05, 0.0], [0.1, 0.05, 2.0]);
    }

    // GUARD. Contract (docs/ARCHITECTURE.md:489), tie rule on the Position path. The Position axis is
    // z = (1, 0, 0) and RefDirection (1e-13, 0, 0) is degenerate. |z_1| = |z_2| = 0 is a tie, k = 1,
    // e = (0, 1, 0), so X = normalize(cross(z, e)) = (0, 0, 1) and Y = cross(z, X) = (0, -1, 0).
    // The sweep uses F = (0, 1, 0), so the local point (-v, u, t) maps to world (t, -u, -v):
    // x in 0..2, y in +-0.1, z in +-0.05.
    #[test]
    fn guard_axis2_placement_3d_tie_on_the_smallest_axis_takes_the_first_index() {
        let extra = "#40=IFCCARTESIANPOINT((0.,0.,0.));\n#41=IFCDIRECTION((1.,0.,0.));\n\
#42=IFCDIRECTION((1.E-13,0.,0.));\n#43=IFCAXIS2PLACEMENT3D(#40,#41,#42);\n";
        let mesh = swept([0.0, 0.0, 2.0], "#43", "(0.,1.,0.)", extra);
        assert_bounds(&mesh, [0.0, -0.1, -0.05], [2.0, 0.1, 0.05]);
    }

    // Contract (docs/ARCHITECTURE.md:489, IFCAXIS2PLACEMENT3D): "degenerate means
    // `|x0 - dot(x0, z) * z| <= 1e-12 * |x0|`". GUARD. The Position of an IFCEXTRUDEDAREASOLID
    // (docs/ARCHITECTURE.md:505: "then transformed by Position") has RefDirection (1e-13, 0, 1) with
    // Axis +z: degenerate, so X = (0, 1, 0) and Y = (-1, 0, 0). The profile's 0.2 side runs along y:
    // x in +-0.05, y in +-0.1, z in 0..2.
    #[test]
    fn guard_placement_reference_one_e_minus_13_tilt_takes_the_perpendicular_fallback() {
        let mesh = extruded("1.E-13,0.,1.");
        assert_bounds(&mesh, [-0.05, -0.1, 0.0], [0.05, 0.1, 2.0]);
    }

    // GUARD. Contract (docs/ARCHITECTURE.md:489): RefDirection (1e-11, 0, 1) is above the threshold,
    // so X = (1, 0, 0): x in +-0.1, y in +-0.05, z in 0..2.
    #[test]
    fn guard_placement_reference_one_e_minus_11_tilt_is_used() {
        let mesh = extruded("1.E-11,0.,1.");
        assert_bounds(&mesh, [-0.1, -0.05, 0.0], [0.1, 0.05, 2.0]);
    }

    // GUARD. Contract (docs/ARCHITECTURE.md:489): the threshold is relative to the reference length.
    // RefDirection (1e-10, 0, 1000) is degenerate (1e-10 <= 1e-12 * 1000), so X = (0, 1, 0) as above.
    #[test]
    fn guard_placement_threshold_is_relative_to_the_reference_length() {
        let mesh = extruded("1.E-10,0.,1000.");
        assert_bounds(&mesh, [-0.05, -0.1, 0.0], [0.05, 0.1, 2.0]);
    }
}
