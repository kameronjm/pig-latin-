//! Acceptance suite for contract v0.4.2 in plumb-math: numerics of length, normalize and degenerate frames (numerics).
//! Each item is one module. Tests named guard_* pin behaviour that must not change; every
//! other test fails on v0.4.1 and passes once v0.4.2 is implemented.

mod numerics {
    //! Acceptance tests for contract v0.4.2 in plumb-math: `length` and `normalize` without
    //! spurious overflow or underflow (the scaled path, and the non-finite rules), and
    //! `Mesh::signed_volume`, which stays about the origin (M3 rejected). Tests whose name starts
    //! with `guard_` pin behaviour that v0.4.2 must keep; every other test fails on the v0.4.1
    //! code in plumb-math/src/lib.rs.

    use plumb_math::{length, normalize, Aabb, Mesh};

    /// |got - want| <= rel * |want|.
    fn rel_close(got: f64, want: f64, rel: f64) -> bool {
        (got - want).abs() <= rel * want.abs()
    }

    // ---- length ----
    // Contract (docs/ARCHITECTURE.md:71, v0.4.2): "NaN if a component is NaN; else +inf if a
    // component is infinite; else sqrt(dot(a, a)) when dot(a, a) is finite and >= 1e-290 (bit for
    // bit as in v0.4.1); else m * sqrt(sum over i of (a_i / m)^2) with m = max_i |a_i|, and 0 when m = 0".

    // FAIL now: dot(a, a) overflows to +inf, so length is +inf (lib.rs:40, `dot(a, a).sqrt()`).
    // Expected 1e160. For [3e200, 4e200, 0] the contract gives 4e200 * 1.25 = 4.9999999999999995e200
    // (python3 -I), within 1e-12 of 5e200. For [1e200, 1e200, 0] it gives 1e200 * sqrt(2).
    #[test]
    fn length_of_a_vector_whose_square_overflows_is_finite() {
        let a = length([1e160, 0.0, 0.0]);
        assert!(
            rel_close(a, 1e160, 1e-12),
            "length([1e160, 0, 0]) = {a:?}, expected 1e160"
        );
        let b = length([3e200, 4e200, 0.0]);
        assert!(
            rel_close(b, 5e200, 1e-12),
            "length([3e200, 4e200, 0]) = {b:?}, expected 5e200"
        );
        let c = length([1e200, 1e200, 0.0]);
        let want = 1e200 * std::f64::consts::SQRT_2;
        assert!(
            rel_close(c, want, 1e-12),
            "length([1e200, 1e200, 0]) = {c:?}, expected 1e200 * sqrt(2) = {want:?}"
        );
    }

    // FAIL now: the squares underflow, so length([3e-170, 4e-170, 0]) is 0 (lib.rs:40), not 5e-170.
    // length([1e-160, 0, 0]) is 9.99994433575849e-161 (subnormal square, relative error 5.6e-6),
    // not 1e-160.
    #[test]
    fn length_of_a_vector_whose_square_underflows_keeps_its_value() {
        let a = length([3e-170, 4e-170, 0.0]);
        assert!(
            rel_close(a, 5e-170, 1e-12),
            "length([3e-170, 4e-170, 0]) = {a:?}, expected 5e-170"
        );
        let b = length([1e-160, 0.0, 0.0]);
        assert!(
            rel_close(b, 1e-160, 1e-12),
            "length([1e-160, 0, 0]) = {b:?}, expected 1e-160"
        );
    }

    // FAIL now: dot(a, a) = 1e-400 underflows to 0, so length is 0 (lib.rs:40). The contract gives
    // m * sqrt(1) = 1e-200 exactly (m = 1e-200, the scaled sum is exactly 1).
    #[test]
    fn length_of_a_tiny_vector_is_its_component() {
        let a = length([1e-200, 0.0, 0.0]);
        assert_eq!(
            a, 1e-200,
            "length([1e-200, 0, 0]) = {a:e}, expected exactly 1e-200"
        );
    }

    // FAIL now: 1e200 * 1e200 overflows, so length is +inf (lib.rs:40). The contract gives
    // m * sqrt(1 + 1) with m = 1e200, bit for bit 1e200 * sqrt(2) (the sum is exactly 2).
    #[test]
    fn length_of_a_huge_pair_is_m_times_root_two() {
        let got = length([1e200, 1e200, 0.0]);
        let want = 1e200 * 2f64.sqrt();
        assert_eq!(
            got.to_bits(),
            want.to_bits(),
            "length([1e200, 1e200, 0]) = {got:e}, expected 1e200 * sqrt(2) = {want:e}"
        );
    }

    // guard: for ordinary vectors (dot(a, a) finite and >= 1e-290) length is the v0.4.1 value bit
    // for bit, computed as sqrt(a0*a0 + a1*a1 + a2*a2) in that order (lib.rs:40). Passes now.
    #[test]
    fn guard_length_of_ordinary_vectors_is_unchanged_bit_for_bit() {
        let vs: [[f64; 3]; 4] = [
            [3.0, 4.0, 0.0],
            [0.1, -0.7, 2.5],
            [1.0e-100, 2.0e-100, 3.0e-100],
            [1.0e10, -2.0e9, 7.5],
        ];
        for v in vs {
            let v041 = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
            let got = length(v);
            assert_eq!(
                got.to_bits(),
                v041.to_bits(),
                "length({v:?}) = {got:?}, v0.4.1 arithmetic gives {v041:?}"
            );
        }
    }

    // guard: the same ordinary lengths as fixed IEEE bit patterns (computed with python3 -I,
    // math.sqrt of the same sum in the same order). Passes now.
    #[test]
    fn guard_length_of_ordinary_vectors_have_the_v041_bits() {
        let cases: [([f64; 3], u64); 4] = [
            // 2.598076211353316
            ([0.1, -0.7, 2.5], 0x4004_c8dc_2e42_3980),
            // 5.0
            ([3.0, 4.0, 0.0], 0x4014_0000_0000_0000),
            // 3.7416573867739416e-100
            ([1.0e-100, 2.0e-100, 3.0e-100], 0x2b4a_3049_3526_41e9),
            // 10198039027.18557
            ([1.0e10, -2.0e9, 7.5], 0x4202_fecd_cf99_7c0c),
        ];
        for (v, want_bits) in cases {
            let got = length(v);
            assert_eq!(
                got.to_bits(),
                want_bits,
                "length({v:?}) = {got:?} (bits {:#018x}), expected bits {want_bits:#018x} ({:?})",
                got.to_bits(),
                f64::from_bits(want_bits)
            );
        }
    }

    // guard: non-finite results as the contract states (NaN if a component is NaN; else +inf if a
    // component is infinite). Passes now: inf squares to inf, and NaN propagates through the sum.
    #[test]
    fn guard_length_of_non_finite_vectors_is_inf_or_nan() {
        let p = length([f64::INFINITY, 0.0, 0.0]);
        assert_eq!(
            p,
            f64::INFINITY,
            "length([inf, 0, 0]) = {p:?}, expected +inf"
        );
        let m = length([f64::NEG_INFINITY, 0.0, 0.0]);
        assert_eq!(
            m,
            f64::INFINITY,
            "length([-inf, 0, 0]) = {m:?}, expected +inf"
        );
        let n = length([f64::NAN, 1.0, 0.0]);
        assert!(n.is_nan(), "length([NaN, 1, 0]) = {n:?}, expected NaN");
        let q = length([f64::INFINITY, f64::NAN, 0.0]);
        assert!(q.is_nan(), "length([inf, NaN, 0]) = {q:?}, expected NaN");
    }

    // ---- normalize ----
    // Contract (docs/ARCHITECTURE.md:73, v0.4.2): "[0,0,0] if length(a) < 1e-15; (v0.4.2) NaN in all
    // three components if a component is not finite; else a_i * (1 / length(a)) when dot(a, a) is
    // finite and >= 1e-290 (as in v0.4.1); else (a_i / m) / length(a / m) with m = max_i |a_i|".

    // FAIL now: length is +inf, so scale(a, 1 / inf = 0) gives [0, 0, 0] (lib.rs:50-54).
    // Expected unit vectors [1, 0, 0], [0.6, 0.8, 0] and [1/sqrt(2), 1/sqrt(2), 0].
    #[test]
    fn normalize_of_a_vector_whose_square_overflows_is_a_unit_vector() {
        let u = normalize([1e200, 0.0, 0.0]);
        assert!(
            rel_close(u[0], 1.0, 1e-12) && u[1] == 0.0 && u[2] == 0.0,
            "normalize([1e200, 0, 0]) = {u:?}, expected [1, 0, 0]"
        );
        let w = normalize([3e200, 4e200, 0.0]);
        assert!(
            rel_close(w[0], 0.6, 1e-12) && rel_close(w[1], 0.8, 1e-12) && w[2] == 0.0,
            "normalize([3e200, 4e200, 0]) = {w:?}, expected [0.6, 0.8, 0]"
        );
        let s = 1.0 / 2f64.sqrt();
        let v = normalize([1e200, 1e200, 0.0]);
        assert!(
            rel_close(v[0], s, 1e-12) && rel_close(v[1], s, 1e-12) && v[2] == 0.0,
            "normalize([1e200, 1e200, 0]) = {v:?}, expected [{s:?}, {s:?}, 0]"
        );
    }

    // FAIL now: length is +inf, so every component becomes 0 (lib.rs:50-54). Expected each
    // component 1 / sqrt(3), computed as (a_i / m) / length(a / m) with m = 1e300.
    #[test]
    fn normalize_of_three_equal_huge_components_has_equal_unit_components() {
        let n = normalize([1e300, 1e300, 1e300]);
        let want = 1.0 / 3f64.sqrt();
        assert!(
            n.iter().all(|c| rel_close(*c, want, 1e-12)),
            "normalize([1e300, 1e300, 1e300]) = {n:?}, expected each component {want:?}"
        );
    }

    // FAIL now: scale(a, 0) gives [inf * 0, 0, 0] = [NaN, 0, 0] for [inf, 0, 0] (lib.rs:54); the
    // other two vectors give [0, NaN, 0] and [0, 0, NaN], so only the infinite component is NaN.
    // The contract says NaN in all three components whenever a component is not finite.
    #[test]
    fn normalize_of_a_vector_with_an_infinite_component_is_all_nan() {
        for a in [
            [f64::INFINITY, 0.0, 0.0],
            [0.0, f64::INFINITY, 0.0],
            [0.0, 0.0, f64::NEG_INFINITY],
        ] {
            let n = normalize(a);
            assert!(
                n.iter().all(|c| c.is_nan()),
                "normalize({a:?}) = {n:?}, expected NaN in all three components"
            );
        }
    }

    // guard: the absolute threshold 1e-15 is kept; a vector shorter than 1e-15 is still [0, 0, 0]
    // (lib.rs:51, `if l < 1e-15`). Passes now.
    #[test]
    fn guard_normalize_below_the_threshold_is_zero() {
        let a = normalize([1e-16, 0.0, 0.0]);
        assert_eq!(
            a, [0.0; 3],
            "normalize([1e-16, 0, 0]) = {a:?}, expected [0, 0, 0]"
        );
        let b = normalize([1e-160, 0.0, 0.0]);
        assert_eq!(
            b, [0.0; 3],
            "normalize([1e-160, 0, 0]) = {b:?}, expected [0, 0, 0]"
        );
        let c = normalize([1e-200, 1e-200, 0.0]);
        assert_eq!(
            c, [0.0; 3],
            "normalize([1e-200, 1e-200, 0]) = {c:?}, expected [0, 0, 0]"
        );
        let d = normalize([0.0; 3]);
        assert_eq!(
            d, [0.0; 3],
            "normalize([0, 0, 0]) = {d:?}, expected [0, 0, 0]"
        );
    }

    // guard: for ordinary vectors normalize is a_i * (1 / length(a)) bit for bit, as in v0.4.1
    // (lib.rs:54, scale(a, 1.0 / l)). [0, 3, 4] gives 0.6000000000000001 (3 * (1 / 5)), not 0.6,
    // so an implementation that divides by l would fail here. Passes now.
    #[test]
    fn guard_normalize_of_an_ordinary_vector_is_unchanged_bit_for_bit() {
        assert_eq!(
            normalize([0.0, 3.0, 4.0]),
            [0.0, 0.6000000000000001, 0.8],
            "normalize([0, 3, 4]) must keep the v0.4.1 bits"
        );
    }

    // guard: the same normalize bits for two more ordinary vectors (python3 -I, c * (1.0 / l)).
    // Passes now.
    #[test]
    fn guard_normalize_of_ordinary_vectors_have_the_v041_bits() {
        let n = normalize([3.0, 4.0, 0.0]);
        assert_eq!(
            n[0].to_bits(),
            0x3fe3_3333_3333_3334,
            "normalize([3, 4, 0])[0] = {:?}",
            n[0]
        );
        assert_eq!(
            n[1].to_bits(),
            0x3fe9_9999_9999_999a,
            "normalize([3, 4, 0])[1] = {:?}",
            n[1]
        );
        assert_eq!(n[2].to_bits(), 0, "normalize([3, 4, 0])[2] = {:?}", n[2]);
        let m = normalize([0.1, -0.7, 2.5]);
        assert_eq!(
            m[0].to_bits(),
            0x3fa3_b4f6_b099_d01f,
            "normalize([0.1, -0.7, 2.5])[0] = {:?}",
            m[0]
        );
        assert_eq!(
            m[1].to_bits(),
            0xbfd1_3e57_da86_961a,
            "normalize([0.1, -0.7, 2.5])[1] = {:?}",
            m[1]
        );
        assert_eq!(
            m[2].to_bits(),
            0x3fee_cac1_73f0_5530,
            "normalize([0.1, -0.7, 2.5])[2] = {:?}",
            m[2]
        );
    }

    // guard: a NaN component gives NaN in all three components, as the contract says. Passes now:
    // the length is NaN, NaN < 1e-15 is false, and every product with NaN is NaN.
    #[test]
    fn guard_normalize_with_a_nan_component_is_all_nan() {
        for a in [[f64::NAN, 0.0, 0.0], [f64::INFINITY, f64::NAN, 0.0]] {
            let n = normalize(a);
            assert!(
                n.iter().all(|c| c.is_nan()),
                "normalize({a:?}) = {n:?}, expected NaN in all three components"
            );
        }
    }

    // ---- Mesh::signed_volume (M3 rejected: it stays about the origin) ----
    // Contract (docs/ARCHITECTURE.md:122, v0.4.2): "sum over triangles of dot(a, cross(b, c)) / 6;
    // (v0.4.2) taken about the origin, so it loses precision far from the origin; plumb-geom does
    // not use it to decide orientation (see below)".

    // guard: an open single triangle a, b, c has signed_volume dot(a, cross(b, c)) / 6 about the
    // origin. a = (0.5, 1, 2), b = (3, 0.5, 1), c = (1, 2.5, 0.25): cross(b, c) = (-2.375, 0.25, 7)
    // and dot = 13.0625, so the value is 13.0625 / 6 = 2.1770833333333335 (python3 -I). A vertex-based
    // sum would give 0 for a single triangle. Passes now (lib.rs:381-388).
    #[test]
    fn guard_signed_volume_of_an_open_triangle_is_origin_based() {
        let m = Mesh {
            positions: vec![[0.5, 1.0, 2.0], [3.0, 0.5, 1.0], [1.0, 2.5, 0.25]],
            triangles: vec![[0, 1, 2]],
        };
        let want = 13.0625 / 6.0;
        let v = m.signed_volume();
        assert_eq!(
            v, want,
            "signed_volume of the open triangle = {v:?}, expected dot(a, cross(b, c)) / 6 = {want:?}"
        );
        let vol = m.volume();
        assert_eq!(
            vol, want,
            "volume of the open triangle = {vol:?}, expected |dot(a, cross(b, c))| / 6 = {want:?}"
        );
    }

    // guard: the unit box (Mesh::box_mesh, outward-oriented) has signed_volume exactly 1 about the
    // origin: the twelve integer triangle terms sum to 6, so 6 / 6 = 1. Passes now (lib.rs:407).
    #[test]
    fn guard_signed_volume_of_the_unit_box_is_one() {
        let unit = Mesh::box_mesh(&Aabb {
            min: [0.0; 3],
            max: [1.0; 3],
        });
        let v = unit.signed_volume();
        assert_eq!(v, 1.0, "signed_volume of the unit box = {v:?}, expected 1");
        let vol = unit.volume();
        assert_eq!(vol, 1.0, "volume of the unit box = {vol:?}, expected 1");
    }

    // guard: the empty mesh has signed_volume 0 (the empty sum divided by 6). Passes now.
    #[test]
    fn guard_signed_volume_of_an_empty_mesh_is_zero() {
        let empty = Mesh {
            positions: vec![],
            triangles: vec![],
        };
        let v = empty.signed_volume();
        assert_eq!(v, 0.0, "signed_volume of an empty mesh = {v:?}, expected 0");
    }
}
