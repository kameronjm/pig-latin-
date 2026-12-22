//! Boss suite for the bug-hunt finding in plumb-gen (contract v0.3.3): `GenSummary` counts use
//! saturating arithmetic, so no options overflow.

use plumb_gen::{generate, GenOptions};

#[test]
fn zero_storeys_with_the_largest_grid_and_ducts_counts_nothing() {
    let opts = GenOptions {
        storeys: 0,
        bays_x: u32::MAX,
        bays_y: u32::MAX,
        ducts_per_storey: u32::MAX,
        clash_ducts: true,
        ..GenOptions::default()
    };
    let (text, s) = generate(&opts);
    assert!(text.starts_with("ISO-10303-21;"));
    assert_eq!(
        (s.storeys, s.columns, s.beams, s.slabs, s.walls, s.doors, s.ducts),
        (0, 0, 0, 0, 0, 0, 0)
    );
    assert_eq!(s.expected_duct_beam_clashes, 0);
}

#[test]
fn ordinary_options_still_count_exactly() {
    let opts = GenOptions::default();
    let (_, s) = generate(&opts);
    let (st, bx, by) = (
        opts.storeys as usize,
        opts.bays_x as usize,
        opts.bays_y as usize,
    );
    assert_eq!(s.columns, st * (bx + 1) * (by + 1));
    assert_eq!(s.beams, st * (bx * (by + 1) + by * (bx + 1)));
}
