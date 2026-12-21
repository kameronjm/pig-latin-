//! Acceptance tests for containment in a mesh of several solids (v0.5.0, docs/ARCHITECTURE.md,
//! plumb-clash "Semantics", `point_in_mesh`).

use plumb_clash::{meshes_intersect, point_in_mesh, ClashEngine, ClashTest, Mesh, Vec3};

fn cuboid(min: Vec3, max: Vec3) -> Mesh {
    let mut mesh = Mesh::default();
    for z in [min[2], max[2]] {
        for (x, y) in [
            (min[0], min[1]),
            (max[0], min[1]),
            (max[0], max[1]),
            (min[0], max[1]),
        ] {
            mesh.positions.push([x, y, z]);
        }
    }
    for [a, b, c, d] in [
        [0u32, 3, 2, 1],
        [4, 5, 6, 7],
        [0, 1, 5, 4],
        [1, 2, 6, 5],
        [2, 3, 7, 6],
        [3, 0, 4, 7],
    ] {
        mesh.triangles.push([a, b, c]);
        mesh.triangles.push([a, c, d]);
    }
    mesh
}

fn join(meshes: &[Mesh]) -> Mesh {
    let mut out = Mesh::default();
    for mesh in meshes {
        let base = out.positions.len() as u32;
        out.positions.extend(&mesh.positions);
        out.triangles
            .extend(mesh.triangles.iter().map(|t| t.map(|i| i + base)));
    }
    out
}

/// The same faces, seen from the other side.
fn turned(mut mesh: Mesh) -> Mesh {
    for t in &mut mesh.triangles {
        t.swap(1, 2);
    }
    mesh
}

/// Every triangle with corners of its own.
fn unwelded(mesh: &Mesh) -> Mesh {
    let mut out = Mesh::default();
    for t in &mesh.triangles {
        let base = out.positions.len() as u32;
        out.positions
            .extend(t.iter().map(|&i| mesh.positions[i as usize]));
        out.triangles.push([base, base + 1, base + 2]);
    }
    out
}

/// Whether `inner` clashes with `outer`: by the free function in both orders and by the engine,
/// which must agree.
fn hit(outer: &Mesh, inner: &Mesh) -> bool {
    let free = meshes_intersect(outer, inner);
    assert_eq!(free, meshes_intersect(inner, outer));
    let engine = ClashEngine::new([(1, outer), (2, inner)]);
    let clashes = engine.run(&ClashTest {
        name: "t".into(),
        set_a: vec![1, 2],
        ..ClashTest::default()
    });
    assert_eq!(clashes.len(), usize::from(free));
    free
}

const BIG: ([f64; 3], [f64; 3]) = ([0.0; 3], [10.0; 3]);

#[test]
fn a_box_inside_overlapping_solids_is_inside() {
    let small = cuboid([6.0, 6.2, 6.4], [7.0, 7.1, 7.2]);
    let big = cuboid(BIG.0, BIG.1);
    let other = cuboid([5.0; 3], [15.0; 3]);
    let third = cuboid([3.0; 3], [9.0; 3]);
    for outer in [
        big.clone(),
        // The same solid twice, three times, four times.
        join(&[big.clone(), big.clone()]),
        join(&[big.clone(), big.clone(), big.clone()]),
        join(&[big.clone(), big.clone(), big.clone(), big.clone()]),
        // Two and three solids that overlap where the small box is.
        join(&[big.clone(), other.clone()]),
        join(&[big.clone(), other.clone(), third.clone()]),
        // All of them turned inside out.
        turned(join(&[big.clone(), other.clone()])),
    ] {
        assert!(hit(&outer, &small));
        assert!(hit(&unwelded(&outer), &small), "corners of their own");
        assert!(point_in_mesh([6.5, 6.6, 6.7], &outer));
        assert!(!point_in_mesh([-1.0, 5.1, 5.2], &outer));
        assert!(!point_in_mesh([20.0, 5.1, 5.2], &outer));
    }
}

#[test]
fn a_box_beside_them_is_not() {
    let two = join(&[cuboid(BIG.0, BIG.1), cuboid([5.0; 3], [15.0; 3])]);
    for at in [
        [-3.0, 2.0, 2.0],
        [-3.0, 6.5, 6.5],
        [12.0, 2.0, 2.0],
        [2.0, 12.0, 12.0],
        [17.0, 7.0, 7.0],
    ] {
        let beside = cuboid(at, [at[0] + 1.0, at[1] + 0.9, at[2] + 0.8]);
        assert!(!hit(&two, &beside), "{at:?}");
        assert!(!hit(&unwelded(&two), &beside), "{at:?}");
    }
}

#[test]
fn a_box_in_a_cavity_is_outside() {
    // A solid with a hollow core: the inner shell faces the hollow.
    let hollow = join(&[cuboid(BIG.0, BIG.1), turned(cuboid([2.0; 3], [8.0; 3]))]);
    let small = cuboid([4.0; 3], [5.0, 5.1, 5.2]);
    assert!(!hit(&hollow, &small));
    assert!(!hit(&unwelded(&hollow), &small));
    // In the wall of the solid it is inside.
    assert!(hit(&hollow, &cuboid([0.5; 3], [1.5, 1.4, 1.3])));
    // A solid in the hollow, with the small box in it.
    let filled = join(&[hollow, cuboid([3.0; 3], [6.0; 3])]);
    assert!(hit(&filled, &small));
}

#[test]
fn a_mesh_with_faces_turned_the_wrong_way_is_judged_by_parity() {
    // Every other triangle of a closed box is turned: from outside, a ray can cross two faces in
    // the same direction, which must not count as inside.
    let mut mixed = cuboid(BIG.0, BIG.1);
    for t in mixed.triangles.iter_mut().step_by(2) {
        t.swap(1, 2);
    }
    let mut half = cuboid(BIG.0, BIG.1);
    for t in &mut half.triangles[..6] {
        t.swap(1, 2);
    }
    for outer in [mixed, half] {
        for at in [
            [-3.0, 2.0, 2.0],
            [-3.0, 5.0, 5.0],
            [-3.0, -3.0, 1.0],
            [4.0, -5.0, 3.0],
            [13.0, 5.0, 5.0],
        ] {
            let beside = cuboid(at, [at[0] + 1.0, at[1] + 0.9, at[2] + 0.8]);
            assert!(!hit(&outer, &beside), "{at:?}");
        }
        assert!(hit(&outer, &cuboid([4.0; 3], [5.0, 5.1, 5.2])));
    }
}

#[test]
fn an_open_mesh_is_judged_as_before() {
    // A box without its lid, twice: the edges of the hole are used in one direction only.
    let mut open = cuboid(BIG.0, BIG.1);
    open.triangles.drain(2..4);
    let twice = join(&[open.clone(), open.clone()]);
    let inside = [4.1, 4.2, 4.3];
    assert!(!point_in_mesh(inside, &twice), "even, and not closed");
    assert!(point_in_mesh(inside, &open), "odd");
}

#[test]
fn triangles_without_an_area_do_not_spoil_the_orientation() {
    // Exporters leave slivers: a triangle that uses a corner twice has no direction.
    let mut two = join(&[cuboid(BIG.0, BIG.1), cuboid([5.0; 3], [15.0; 3])]);
    two.triangles.push([0, 0, 1]);
    two.triangles.push([3, 3, 3]);
    assert!(hit(&two, &cuboid([6.0; 3], [7.0, 7.1, 7.2])));
}
