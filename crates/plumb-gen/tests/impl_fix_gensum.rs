//! GenSummary arithmetic with extreme options: counts saturate, and zero storeys never allocate
//! for the grid (contract v0.3.3, plumb-gen GenSummary).

use plumb_gen::{generate, GenOptions};

#[test]
fn gen_summary_zero_storeys_with_huge_grid_does_not_overflow() {
    let opts = GenOptions {
        storeys: 0,
        bays_x: u32::MAX,
        bays_y: u32::MAX,
        ..GenOptions::default()
    };
    let (_text, summary) = generate(&opts);
    assert_eq!(summary.storeys, 0);
    assert_eq!(summary.columns, 0);
    assert_eq!(summary.beams, 0);
    assert_eq!(summary.expected_duct_beam_clashes, 0);
}

#[test]
fn zero_storeys_huge_grid_returns_header_only_text() {
    let opts = GenOptions {
        storeys: 0,
        bays_x: u32::MAX,
        bays_y: u32::MAX,
        ducts_per_storey: u32::MAX,
        clash_ducts: true,
        ..GenOptions::default()
    };
    let (text, summary) = generate(&opts);
    assert!(text.starts_with("ISO-10303-21;"));
    assert!(text.ends_with("END-ISO-10303-21;\n"));
    assert_eq!(summary.storeys, 0);
    assert_eq!(summary.ducts, 0);
    assert_eq!(summary.slabs, 0);
    assert_eq!(summary.walls, 0);
    assert_eq!(summary.doors, 0);
    assert_eq!(summary.expected_duct_beam_clashes, 0);
}

#[test]
fn zero_storeys_default_summary_counts_are_zero() {
    let opts = GenOptions {
        storeys: 0,
        ..GenOptions::default()
    };
    let (_text, summary) = generate(&opts);
    assert_eq!(summary.storeys, 0);
    assert_eq!(summary.columns, 0);
    assert_eq!(summary.beams, 0);
    assert_eq!(summary.slabs, 0);
    assert_eq!(summary.walls, 0);
    assert_eq!(summary.doors, 0);
    assert_eq!(summary.ducts, 0);
    assert_eq!(summary.expected_duct_beam_clashes, 0);
}

#[test]
fn zero_bays_with_storeys_counts_one_column_per_storey() {
    let opts = GenOptions {
        storeys: 2,
        bays_x: 0,
        bays_y: 0,
        ducts_per_storey: 1,
        clash_ducts: true,
        ..GenOptions::default()
    };
    let (_text, summary) = generate(&opts);
    assert_eq!(summary.columns, 2);
    assert_eq!(summary.beams, 0);
    assert_eq!(summary.expected_duct_beam_clashes, 0);
    assert_eq!(summary.ducts, 2);
}

#[test]
fn default_options_summary_unchanged() {
    let (_text, summary) = generate(&GenOptions::default());
    assert_eq!(summary.storeys, 3);
    assert_eq!(summary.columns, 3 * 5 * 4);
    assert_eq!(summary.beams, 3 * (4 * 4 + 3 * 5));
    assert_eq!(summary.ducts, 6);
    assert_eq!(summary.expected_duct_beam_clashes, 3 * 3);
}
