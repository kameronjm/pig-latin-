//! Independent acceptance suite for plumb-core (Session and the four MCP tools).
//! Written from docs/ARCHITECTURE.md (contract v0.3), sections "plumb-core: the Session" and
//! its dependencies. Models are small `plumb_gen` buildings whose geometry is derived below.
//!
//! Model rules used throughout (metres; `base()` = 2 storeys, 3 bays in x, 2 bays in y,
//! bay 6.0 m, storey height H = 3.5 m, 2 ducts per storey, clash ducts on):
//!   X = 18, Y = 12, S*H = 7.0. Model extents: x -0.4..18.4, y -0.4..12.4, z -0.25..6.75.
//!   Column C-L{k}-{i}-{j}: x i*6 +-0.2, y j*6 +-0.2, z 3.5(k-1)..+2.75.
//!   Expected duct/beam clashes = S * ceil(2/2) * (3-1) = 4 (each even duct crosses the two
//!   inner y-direction beams of its storey).

use base64::Engine as _;
use plumb_core::{
    Aabb, ClashKind, ClashSpec, CoreError, EditOp, ElementDetails, ElementRow, Image, PlumbTools,
    PropValue, PropertyValue, Query, RenderSpec, Session,
};
use plumb_edit::EditError;
use plumb_gen::{generate, GenOptions, GenSummary};
use plumb_mcp::{Content, ToolHandler, ToolResult};
use plumb_render::HIGHLIGHT;
use plumb_step::StepFile;
use serde_json::{json, Value};
use std::path::PathBuf;

// ---------------------------------------------------------------- helpers

/// 2 storeys, 3 x 2 bays, millimetres, 2 ducts per storey.
fn base() -> GenOptions {
    GenOptions {
        storeys: 2,
        bays_x: 3,
        bays_y: 2,
        ..GenOptions::default()
    }
}

/// Same model in metres.
fn metres() -> GenOptions {
    GenOptions {
        millimetres: false,
        ..base()
    }
}

fn open_model(opts: &GenOptions) -> (Session, GenSummary) {
    let (text, sum) = generate(opts);
    let s = Session::from_bytes(text.as_bytes()).expect("generated model parses");
    (s, sum)
}

/// Elements (products that are not spatial or openings) in the generated model.
fn element_total(sum: &GenSummary) -> usize {
    sum.columns + sum.beams + sum.slabs + sum.walls + sum.doors + sum.ducts
}

fn tmp(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "plumb_core_spec_b_{}_{}.ifc",
        std::process::id(),
        name
    ))
}

fn q(types: &[&str]) -> Query {
    Query {
        types: types.iter().map(|t| t.to_string()).collect(),
        ..Default::default()
    }
}

fn clash_spec(a: &[&str], b: Option<&[&str]>) -> ClashSpec {
    ClashSpec {
        a: q(a),
        b: b.map(q),
        tolerance: 0.0,
        clearance: None,
        limit: None,
    }
}

/// The one element of `ifc_type` with exactly this name.
fn find(s: &Session, ifc_type: &str, name: &str) -> ElementRow {
    let query = Query {
        types: vec![ifc_type.to_string()],
        name: Some(name.to_string()),
        ..Default::default()
    };
    let rows: Vec<ElementRow> = s
        .search(&query)
        .into_iter()
        .filter(|r| r.name.as_deref() == Some(name))
        .collect();
    assert_eq!(
        rows.len(),
        1,
        "expected exactly one {ifc_type} named {name}"
    );
    rows.into_iter().next().unwrap()
}

fn approx(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-6
}

fn assert_box(b: Option<Aabb>, min: [f64; 3], max: [f64; 3]) {
    let b = b.expect("bounds present");
    for k in 0..3 {
        assert!(
            approx(b.min[k], min[k]),
            "min[{k}] {} != {}",
            b.min[k],
            min[k]
        );
        assert!(
            approx(b.max[k], max[k]),
            "max[{k}] {} != {}",
            b.max[k],
            max[k]
        );
    }
}

fn prop(d: &ElementDetails, pset: &str, name: &str) -> Option<PropValue> {
    d.property_sets
        .iter()
        .filter(|p| p.name == pset)
        .flat_map(|p| p.properties.iter())
        .find(|(n, _)| n == name)
        .map(|(_, v)| v.clone())
}

fn count_colour(img: &Image, c: [u8; 3]) -> usize {
    img.pixels
        .chunks_exact(3)
        .filter(|p| p[0] == c[0] && p[1] == c[1] && p[2] == c[2])
        .count()
}

fn json_of(r: &ToolResult) -> Value {
    assert!(!r.is_error, "tool returned an error result");
    match &r.content[0] {
        Content::Text(t) => serde_json::from_str(t).expect("tool text is JSON"),
        other => panic!("expected a text item first, got {other:?}"),
    }
}

fn is_sorted_disjoint(a: &[u64], b: &[u64]) -> bool {
    a.windows(2).all(|w| w[0] < w[1])
        && b.windows(2).all(|w| w[0] < w[1])
        && a.iter().all(|x| !b.contains(x))
}

// ---------------------------------------------------------------- open / from_bytes / from_file

#[test]
fn open_reads_temp_file_and_records_path() {
    // Model is written to a temp file; path() and summary.path report it.
    let (text, sum) = generate(&base());
    let p = tmp("open");
    std::fs::write(&p, text.as_bytes()).unwrap();
    let mut s = Session::open(&p).expect("open");
    assert_eq!(s.path(), Some(p.as_path()));
    let summary = s.summary();
    assert_eq!(summary.path.as_deref(), Some(p.to_string_lossy().as_ref()));
    assert_eq!(summary.elements, element_total(&sum));
    let _ = std::fs::remove_file(&p);
}

#[test]
fn from_bytes_has_no_path() {
    let (mut s, _) = open_model(&base());
    assert!(s.path().is_none());
    assert!(s.summary().path.is_none());
}

#[test]
fn from_file_wraps_parsed_file_like_from_bytes() {
    // from_file over a parsed StepFile gives the same summary as from_bytes.
    let (text, _) = generate(&base());
    let file = StepFile::parse(text.as_bytes()).expect("parse");
    let n = file.len();
    let mut a = Session::from_file(file);
    assert!(a.path().is_none());
    assert_eq!(a.file().len(), n);
    let mut b = Session::from_bytes(text.as_bytes()).unwrap();
    assert_eq!(a.summary(), b.summary());
}

#[test]
fn open_missing_file_is_error() {
    let p = tmp("does_not_exist");
    let _ = std::fs::remove_file(&p);
    assert!(Session::open(&p).is_err());
}

#[test]
fn from_bytes_rejects_non_step_input() {
    assert!(Session::from_bytes(b"this is not a STEP file").is_err());
}

// ---------------------------------------------------------------- resolve

#[test]
fn resolve_accepts_hash_and_bare_digits() {
    let (s, _) = open_model(&base());
    let id = find(&s, "IfcColumn", "C-L1-0-0").id;
    assert_eq!(s.resolve(&format!("#{id}")), Some(id));
    assert_eq!(s.resolve(&id.to_string()), Some(id));
}

#[test]
fn resolve_accepts_global_id() {
    let (s, _) = open_model(&base());
    let row = find(&s, "IfcBeam", "B-L2-1");
    assert_eq!(s.resolve(&row.global_id), Some(row.id));
}

#[test]
fn resolve_trims_surrounding_space() {
    let (s, _) = open_model(&base());
    let row = find(&s, "IfcBeam", "B-L1-2");
    assert_eq!(s.resolve(&format!("  #{}  ", row.id)), Some(row.id));
    assert_eq!(s.resolve(&format!(" {} ", row.global_id)), Some(row.id));
}

#[test]
fn resolve_finds_spatial_storey() {
    // Storeys are spatial entries; they resolve by bare id, #id and GlobalId.
    let (mut s, _) = open_model(&base());
    let storey = s.summary().storeys[1].clone();
    assert_eq!(s.resolve(&format!("#{}", storey.id)), Some(storey.id));
    assert_eq!(s.resolve(&storey.global_id), Some(storey.id));
}

#[test]
fn resolve_rejects_junk_and_unknown_references() {
    let (s, _) = open_model(&base());
    let gid = find(&s, "IfcColumn", "C-L1-0-0").global_id;
    let mut altered = gid.clone();
    let last = altered.pop().unwrap();
    altered.push(if last == 'A' { 'B' } else { 'A' });
    for junk in [
        "",
        "#",
        "#x",
        "abc",
        "-1",
        "#99999999",
        "99999999",
        altered.as_str(),
    ] {
        assert_eq!(
            s.resolve(junk),
            None,
            "reference {junk:?} should not resolve"
        );
    }
}

#[test]
fn resolve_rejects_non_product_entity_and_row_too() {
    // A cartesian point is neither element nor spatial, so it does not resolve.
    let (s, _) = open_model(&base());
    let pt = s.file().of_type("IFCCARTESIANPOINT")[0].id;
    assert_eq!(s.resolve(&format!("#{pt}")), None);
    assert!(s.row(pt).is_none());
}

// ---------------------------------------------------------------- rows and search

#[test]
fn row_of_element_has_type_name_and_storey() {
    let (s, _) = open_model(&base());
    let col = find(&s, "IfcColumn", "C-L2-2-1");
    let row = s.row(col.id).expect("row");
    assert_eq!(row, col);
    assert_eq!(row.ifc_type, "IfcColumn");
    assert_eq!(row.name.as_deref(), Some("C-L2-2-1"));
    assert_eq!(row.storey.as_deref(), Some("Level 2"));
    assert_eq!(row.global_id.len(), 22);
}

#[test]
fn row_of_storey_and_unknown_ids() {
    let (mut s, _) = open_model(&base());
    let storey = s.summary().storeys[0].clone();
    let row = s.row(storey.id).expect("storey row");
    assert_eq!(row.ifc_type, "IfcBuildingStorey");
    assert_eq!(row.name.as_deref(), Some("Level 1"));
    assert!(s.row(0).is_none());
    assert!(s.row(u64::MAX).is_none());
}

#[test]
fn search_by_type_counts_every_column() {
    // Columns: S * (bays_x+1) * (bays_y+1) = 2 * 4 * 3 = 24.
    let (s, sum) = open_model(&base());
    let rows = s.search(&q(&["IfcColumn"]));
    assert_eq!(rows.len(), sum.columns);
    assert_eq!(rows.len(), 24);
    assert!(rows.iter().all(|r| r.ifc_type == "IfcColumn"));
}

#[test]
fn search_matches_index_order_and_ids_ascend() {
    let (s, _) = open_model(&base());
    let query = q(&["IfcBeam", "IfcWall"]);
    let got: Vec<u64> = s.search(&query).iter().map(|r| r.id).collect();
    let expected: Vec<u64> = s
        .index()
        .search(s.file(), &query)
        .iter()
        .map(|e| e.id)
        .collect();
    assert_eq!(got, expected);
    assert!(got.windows(2).all(|w| w[0] < w[1]));
}

#[test]
fn search_name_is_case_insensitive_substring() {
    // Level 2 columns: names start with "C-L2-"; 4 * 3 = 12 of them.
    let (s, _) = open_model(&base());
    let query = Query {
        name: Some("c-l2-".into()),
        ..q(&["IfcColumn"])
    };
    let rows = s.search(&query);
    assert_eq!(rows.len(), 12);
    assert!(rows
        .iter()
        .all(|r| r.name.as_deref().unwrap().starts_with("C-L2-")));
}

#[test]
fn search_storey_filter_combines_with_type() {
    // Beams per storey: bays_x*(bays_y+1) + bays_y*(bays_x+1) = 9 + 8 = 17.
    let (s, sum) = open_model(&base());
    let query = Query {
        storey: Some("level 2".into()),
        ..q(&["IfcBeam"])
    };
    let rows = s.search(&query);
    assert_eq!(rows.len(), sum.beams / sum.storeys);
    assert_eq!(rows.len(), 17);
    assert!(rows.iter().all(|r| r.storey.as_deref() == Some("Level 2")));
}

#[test]
fn search_by_global_id_finds_exactly_that_element() {
    let (s, _) = open_model(&base());
    let row = find(&s, "IfcDoor", "D-L1");
    let query = Query {
        global_ids: vec![row.global_id.clone()],
        ..Default::default()
    };
    assert_eq!(s.search(&query), vec![row]);
}

#[test]
fn search_limit_is_applied_last() {
    let (s, _) = open_model(&base());
    let all = s.search(&q(&["IfcColumn"]));
    let limited = s.search(&Query {
        limit: Some(3),
        ..q(&["IfcColumn"])
    });
    assert_eq!(limited.len(), 3);
    assert_eq!(limited, all[..3].to_vec());
}

#[test]
fn search_property_filter_with_pset_and_value() {
    // Walls carry Pset_WallCommon.FireRating = '60': 4 walls per storey, 8 in total.
    let (s, sum) = open_model(&base());
    let hit = Query {
        property: Some(plumb_core::PropertyFilter {
            pset: Some("Pset_WallCommon".into()),
            name: "FireRating".into(),
            value: Some("60".into()),
        }),
        ..q(&["IfcWall"])
    };
    assert_eq!(s.search(&hit).len(), sum.walls);
    let miss = Query {
        property: Some(plumb_core::PropertyFilter {
            pset: Some("Pset_WallCommon".into()),
            name: "FireRating".into(),
            value: Some("61".into()),
        }),
        ..q(&["IfcWall"])
    };
    assert!(s.search(&miss).is_empty());
}

#[test]
fn search_property_bool_and_text_values() {
    // LoadBearing is a boolean true on every column; Reference is text on ducts.
    let (s, sum) = open_model(&base());
    let bool_q = Query {
        property: Some(plumb_core::PropertyFilter {
            pset: None,
            name: "LoadBearing".into(),
            value: Some("true".into()),
        }),
        ..Default::default()
    };
    let cols: Vec<_> = s
        .search(&bool_q)
        .into_iter()
        .filter(|r| r.ifc_type == "IfcColumn")
        .collect();
    assert_eq!(cols.len(), sum.columns);
    let text_q = Query {
        property: Some(plumb_core::PropertyFilter {
            pset: None,
            name: "Reference".into(),
            value: Some("DUCT-L2-1".into()),
        }),
        ..Default::default()
    };
    let hits = s.search(&text_q);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].name.as_deref(), Some("Duct L2-1"));
}

#[test]
fn search_with_no_match_is_empty() {
    let (s, _) = open_model(&base());
    let query = Query {
        name: Some("no such element".into()),
        ..Default::default()
    };
    assert!(s.search(&query).is_empty());
}

// ---------------------------------------------------------------- details

#[test]
fn details_property_sets_equal_index_view() {
    let (mut s, _) = open_model(&base());
    let id = find(&s, "IfcColumn", "C-L1-0-0").id;
    let d = s.details(id).expect("details");
    assert_eq!(d.property_sets, s.index().property_sets(s.file(), id));
    assert_eq!(d.row, s.row(id).unwrap());
    assert!(d
        .property_sets
        .iter()
        .any(|p| p.name == "Pset_ColumnCommon"));
}

#[test]
fn details_wall_property_values_are_typed() {
    // IFCBOOLEAN(.T.) -> Bool(true); IFCLABEL('60') -> Text("60").
    let (mut s, _) = open_model(&base());
    let id = find(&s, "IfcWall", "W-L1-S").id;
    let d = s.details(id).expect("details");
    assert_eq!(
        prop(&d, "Pset_WallCommon", "IsExternal"),
        Some(PropValue::Bool(true))
    );
    assert_eq!(
        prop(&d, "Pset_WallCommon", "FireRating"),
        Some(PropValue::Text("60".into()))
    );
}

#[test]
fn details_duct_reference_text_and_container() {
    let (mut s, _) = open_model(&base());
    let duct = find(&s, "IfcDuctSegment", "Duct L1-2");
    let storey1 = s.summary().storeys[0].id;
    let d = s.details(duct.id).expect("details");
    assert_eq!(
        prop(&d, "Pset_DuctSegmentCommon", "Reference"),
        Some(PropValue::Text("DUCT-L1-2".into()))
    );
    assert_eq!(d.container, Some(storey1));
    assert_eq!(d.row.storey.as_deref(), Some("Level 1"));
}

#[test]
fn details_bounds_are_the_column_box_in_metres() {
    // C-L1-0-0 at the origin: x,y +-0.2, z 0..2.75 (H - 0.75).
    let (mut s, _) = open_model(&base());
    let id = find(&s, "IfcColumn", "C-L1-0-0").id;
    let d = s.details(id).expect("details");
    assert_box(d.bounds, [-0.2, -0.2, 0.0], [0.2, 0.2, 2.75]);
}

#[test]
fn details_unknown_id_is_none() {
    let (mut s, _) = open_model(&base());
    assert!(s.details(987_654_321).is_none());
}

// ---------------------------------------------------------------- bounds and summary

#[test]
fn bounds_equal_model_extents_in_millimetres_model() {
    // x -0.4..18.4, y -0.4..12.4, z -0.25 (slab L1) .. 6.75 (beams/walls L2 top).
    let (mut s, _) = open_model(&base());
    assert_box(s.bounds(), [-0.4, -0.4, -0.25], [18.4, 12.4, 6.75]);
}

#[test]
fn bounds_equal_model_extents_in_metres_model() {
    let (mut s, _) = open_model(&metres());
    assert_box(s.bounds(), [-0.4, -0.4, -0.25], [18.4, 12.4, 6.75]);
}

#[test]
fn summary_fields_for_base_model() {
    let (mut s, sum) = open_model(&base());
    let m = s.summary();
    assert_eq!(m.schema, "IFC4");
    assert_eq!(m.entities, sum.entities);
    assert_eq!(m.elements, element_total(&sum));
    assert_eq!(m.elements, 74);
    // Spatial entries: IfcSite, IfcBuilding and one IfcBuildingStorey per storey (IfcProject is not spatial).
    assert_eq!(m.spatial, sum.storeys + 2);
    assert!(approx(m.length_unit_scale, 0.001));
    assert_eq!(m.undo_depth, 0);
    assert_eq!(m.redo_depth, 0);
    assert_eq!(m.bounds, s.bounds());
}

#[test]
fn summary_length_unit_is_one_for_metres_model() {
    let (mut s, _) = open_model(&metres());
    assert!(approx(s.summary().length_unit_scale, 1.0));
}

#[test]
fn summary_storeys_are_sorted_with_elevations() {
    // Storey k is named "Level k+1" with elevation k*H metres (model units are mm).
    let (mut s, sum) = open_model(&base());
    let m = s.summary();
    assert_eq!(m.storeys.len(), sum.storeys);
    for (k, st) in m.storeys.iter().enumerate() {
        assert_eq!(
            st.name.as_deref(),
            Some(format!("Level {}", k + 1).as_str())
        );
        let elev = st.elevation.expect("elevation") * m.length_unit_scale;
        assert!(
            approx(elev, k as f64 * 3.5),
            "elevation {elev} for storey {k}"
        );
    }
}

#[test]
fn summary_counts_by_type_are_exact_and_sorted() {
    let (mut s, sum) = open_model(&base());
    let m = s.summary();
    let count = |t: &str| {
        m.counts_by_type
            .iter()
            .find(|(n, _)| n == t)
            .map(|(_, c)| *c)
    };
    assert_eq!(count("IfcColumn"), Some(sum.columns));
    assert_eq!(count("IfcBeam"), Some(sum.beams));
    assert_eq!(count("IfcDuctSegment"), Some(sum.ducts));
    assert_eq!(count("IfcDoor"), Some(sum.doors));
    assert_eq!(count("IfcWall"), Some(sum.walls));
    assert_eq!(count("IfcSlab"), Some(sum.slabs));
    // Sorted by count descending, then name ascending.
    assert!(m
        .counts_by_type
        .windows(2)
        .all(|w| w[0].1 > w[1].1 || (w[0].1 == w[1].1 && w[0].0 <= w[1].0)));
}

// ---------------------------------------------------------------- mesh cache and moves

#[test]
fn mesh_bounds_shift_by_delta_after_move_in_millimetres() {
    // Move by [1000, -500, 250] model units (mm) = [1.0, -0.5, 0.25] m. Cached mesh must be dropped.
    let (mut s, _) = open_model(&base());
    let id = find(&s, "IfcColumn", "C-L1-1-1").id;
    let before = s.mesh(id).expect("mesh before").aabb();
    assert_box(Some(before), [5.8, 5.8, 0.0], [6.2, 6.2, 2.75]);
    s.apply(&[EditOp::Move {
        id,
        delta: [1000.0, -500.0, 250.0],
    }])
    .expect("move");
    let after = s.mesh(id).expect("mesh after").aabb();
    assert!(approx(after.min[0] - before.min[0], 1.0));
    assert!(approx(after.max[0] - before.max[0], 1.0));
    assert!(approx(after.min[1] - before.min[1], -0.5));
    assert!(approx(after.max[1] - before.max[1], -0.5));
    assert!(approx(after.min[2] - before.min[2], 0.25));
    assert!(approx(after.max[2] - before.max[2], 0.25));
    assert_eq!(s.details(id).unwrap().bounds, Some(after));
}

#[test]
fn mesh_bounds_shift_by_delta_after_move_in_metres() {
    let (mut s, _) = open_model(&metres());
    let id = find(&s, "IfcColumn", "C-L1-1-1").id;
    let before = s.mesh(id).expect("mesh").aabb();
    s.apply(&[EditOp::Move {
        id,
        delta: [0.5, -0.25, 1.0],
    }])
    .expect("move");
    let after = s.mesh(id).expect("mesh").aabb();
    assert!(approx(after.min[0] - before.min[0], 0.5));
    assert!(approx(after.min[1] - before.min[1], -0.25));
    assert!(approx(after.min[2] - before.min[2], 1.0));
    assert!(approx(after.max[0] - before.max[0], 0.5));
}

#[test]
fn mesh_of_unknown_id_is_none() {
    let (mut s, _) = open_model(&base());
    assert!(s.mesh(987_654_321).is_none());
}

// ---------------------------------------------------------------- clash

#[test]
fn clash_ducts_against_beams_total_is_expected() {
    // Ducts in a, beams in b: exactly expected_duct_beam_clashes (= 4) hard clashes.
    let (mut s, sum) = open_model(&base());
    assert_eq!(sum.expected_duct_beam_clashes, 4);
    let report = s.clash(&clash_spec(&["IfcDuctSegment"], Some(&["IfcBeam"][..])));
    assert_eq!(report.total, sum.expected_duct_beam_clashes);
    assert_eq!(report.clashes.len(), report.total);
    assert_eq!(report.set_a, sum.ducts);
    assert_eq!(report.set_b, sum.beams);
}

#[test]
fn clash_rows_are_hard_duct_beam_pairs() {
    let (mut s, _) = open_model(&base());
    let report = s.clash(&clash_spec(&["IfcDuctSegment"], Some(&["IfcBeam"][..])));
    for row in &report.clashes {
        assert_eq!(row.kind, ClashKind::Hard);
        assert_eq!(row.a.ifc_type, "IfcDuctSegment");
        assert_eq!(row.b.ifc_type, "IfcBeam");
        assert!(approx(row.distance, 0.0));
    }
}

#[test]
fn clash_without_limit_lists_every_clash() {
    let (mut s, _) = open_model(&base());
    let report = s.clash(&clash_spec(&["IfcDuctSegment"], Some(&["IfcBeam"][..])));
    assert_eq!(report.clashes.len(), 4);
}

#[test]
fn clash_limit_truncates_but_keeps_total() {
    let (mut s, _) = open_model(&base());
    let full = s.clash(&clash_spec(&["IfcDuctSegment"], Some(&["IfcBeam"][..])));
    let mut spec = clash_spec(&["IfcDuctSegment"], Some(&["IfcBeam"][..]));
    spec.limit = Some(1);
    let cut = s.clash(&spec);
    assert_eq!(cut.total, full.total);
    assert_eq!(cut.clashes.len(), 1);
    assert_eq!(cut.clashes[0], full.clashes[0]);
}

#[test]
fn clash_limit_zero_lists_nothing_but_counts() {
    let (mut s, _) = open_model(&base());
    let mut spec = clash_spec(&["IfcDuctSegment"], Some(&["IfcBeam"][..]));
    spec.limit = Some(0);
    let report = s.clash(&spec);
    assert!(report.clashes.is_empty());
    assert_eq!(report.total, 4);
}

#[test]
fn clash_tolerance_drops_thin_overlaps() {
    // Each duct/beam overlap box is 0.3 m thick in x and z, so tolerance 0.2 keeps all, 0.5 drops all.
    let (mut s, _) = open_model(&base());
    let mut spec = clash_spec(&["IfcDuctSegment"], Some(&["IfcBeam"][..]));
    spec.tolerance = 0.2;
    assert_eq!(s.clash(&spec).total, 4);
    spec.tolerance = 0.5;
    assert_eq!(s.clash(&spec).total, 0);
}

#[test]
fn clash_single_set_ducts_have_no_clashes() {
    // Even and odd ducts of one storey are 0.3 m apart in y, and storeys are separated in z.
    let (mut s, _) = open_model(&base());
    let report = s.clash(&clash_spec(&["IfcDuctSegment"], None));
    assert_eq!(report.total, 0);
    assert!(report.clashes.is_empty());
    assert_eq!(report.set_b, 0);
}

#[test]
fn clash_door_against_host_wall_is_none() {
    // The door sits in an opening of its host wall; fills pairs are ignored.
    let (mut s, _) = open_model(&base());
    let report = s.clash(&clash_spec(&["IfcDoor"], Some(&["IfcWall"])));
    assert_eq!(report.total, 0);
    assert_eq!(report.set_a, 2);
    assert_eq!(report.set_b, 8);
}

#[test]
fn clash_single_set_doors_and_walls_never_pair_a_door() {
    // Single-set run over doors and walls: no clash row involves a door.
    let (mut s, _) = open_model(&base());
    let report = s.clash(&clash_spec(&["IfcDoor", "IfcWall"], None));
    assert!(report
        .clashes
        .iter()
        .all(|r| r.a.ifc_type != "IfcDoor" && r.b.ifc_type != "IfcDoor"));
}

#[test]
fn clash_clearance_reports_the_gap_between_odd_ducts_and_beams() {
    // Odd ducts sit 0.10 m below the beams (duct top H-0.85, beam bottom H-0.75). Clearance 0.15
    // reports those pairs at distance 0.10; the hard clashes are unchanged.
    let (mut s, sum) = open_model(&base());
    let mut spec = clash_spec(&["IfcDuctSegment"], Some(&["IfcBeam"][..]));
    spec.clearance = Some(0.15);
    let report = s.clash(&spec);
    let hard = report
        .clashes
        .iter()
        .filter(|r| r.kind == ClashKind::Hard)
        .count();
    let soft: Vec<_> = report
        .clashes
        .iter()
        .filter(|r| r.kind == ClashKind::Clearance)
        .collect();
    assert_eq!(hard, sum.expected_duct_beam_clashes);
    // One odd duct per storey, crossing the inner beams along y: storeys * (bays_x - 1) = 4.
    assert_eq!(soft.len(), 4);
    assert!(soft.iter().all(|r| approx(r.distance, 0.10)));
    assert_eq!(report.total, report.clashes.len());
}

#[test]
fn clash_clearance_below_gap_reports_nothing_extra() {
    let (mut s, sum) = open_model(&base());
    let mut spec = clash_spec(&["IfcDuctSegment"], Some(&["IfcBeam"][..]));
    spec.clearance = Some(0.05);
    let report = s.clash(&spec);
    assert_eq!(report.total, sum.expected_duct_beam_clashes);
    assert!(report.clashes.iter().all(|r| r.kind == ClashKind::Hard));
}

#[test]
fn clash_empty_query_set_gives_zero() {
    let (mut s, _) = open_model(&base());
    let report = s.clash(&clash_spec(&["IfcPile"], Some(&["IfcBeam"][..])));
    assert_eq!(report.set_a, 0);
    assert_eq!(report.total, 0);
}

#[test]
fn clash_is_deterministic_across_sessions() {
    let (text, _) = generate(&base());
    let mut a = Session::from_bytes(text.as_bytes()).unwrap();
    let mut b = Session::from_bytes(text.as_bytes()).unwrap();
    let spec = clash_spec(&["IfcDuctSegment"], Some(&["IfcBeam"][..]));
    assert_eq!(a.clash(&spec), b.clash(&spec));
}

// ---------------------------------------------------------------- render

#[test]
fn render_default_is_800_by_600() {
    let (mut s, _) = open_model(&base());
    let img = s.render(&RenderSpec::default()).expect("render");
    assert_eq!((img.width, img.height), (800, 600));
    assert_eq!(img.pixels.len(), 800 * 600 * 3);
}

#[test]
fn render_custom_size_is_honoured() {
    let (mut s, _) = open_model(&base());
    let spec = RenderSpec {
        width: Some(320),
        height: Some(200),
        ..Default::default()
    };
    let img = s.render(&spec).expect("render");
    assert_eq!((img.width, img.height), (320, 200));
    assert_eq!(img.pixels.len(), 320 * 200 * 3);
}

#[test]
fn render_without_highlight_has_no_highlight_colour() {
    let (mut s, _) = open_model(&base());
    let spec = RenderSpec {
        width: Some(320),
        height: Some(200),
        ..Default::default()
    };
    let img = s.render(&spec).expect("render");
    assert_eq!(count_colour(&img, HIGHLIGHT), 0);
}

#[test]
fn render_highlight_by_id_and_by_guid_gives_highlight_pixels() {
    // Highlighted pixels are HIGHLIGHT shaded by 0.35 + 0.65 |n.L| (never exactly HIGHLIGHT on the
    // axis-aligned faces of a generated model), so count red-dominant pixels instead: no colour of
    // color_for_type is red-dominant, and dimmed items are blended toward the background.
    let (mut s, _) = open_model(&base());
    let col = find(&s, "IfcColumn", "C-L2-1-1");
    let spec = |h: Vec<String>| RenderSpec {
        width: Some(320),
        height: Some(200),
        highlight: h,
        ..Default::default()
    };
    let by_id = s.render(&spec(vec![format!("#{}", col.id)])).unwrap();
    let by_gid = s.render(&spec(vec![col.global_id.clone()])).unwrap();
    let plain = s.render(&spec(vec![])).unwrap();
    assert!(count_highlight_shade(&by_id) > 0);
    assert_eq!(by_id.pixels, by_gid.pixels);
    assert_eq!(count_highlight_shade(&plain), 0);
}

fn count_highlight_shade(img: &Image) -> usize {
    img.pixels
        .chunks(3)
        .filter(|p| p[0] as u32 > 2 * p[1] as u32 + 20 && p[0] as u32 > 2 * p[2] as u32 + 20)
        .count()
}

#[test]
fn render_view_names_are_case_insensitive() {
    let (mut s, _) = open_model(&base());
    for v in ["TOP", "Front", "right", "Iso", "top"] {
        let spec = RenderSpec {
            view: Some(v.into()),
            width: Some(64),
            height: Some(48),
            ..Default::default()
        };
        let img = s.render(&spec).unwrap_or_else(|e| panic!("view {v}: {e}"));
        assert_eq!((img.width, img.height), (64, 48));
    }
}

#[test]
fn render_unknown_view_is_invalid() {
    let (mut s, _) = open_model(&base());
    let spec = RenderSpec {
        view: Some("sideways".into()),
        ..Default::default()
    };
    assert!(matches!(s.render(&spec), Err(CoreError::Invalid(_))));
}

#[test]
fn render_bad_sizes_are_invalid() {
    let (mut s, _) = open_model(&base());
    for (w, h) in [
        (Some(0), Some(100)),
        (Some(100), Some(0)),
        (Some(4097), Some(100)),
        (Some(100), Some(4097)),
    ] {
        let spec = RenderSpec {
            width: w,
            height: h,
            ..Default::default()
        };
        assert!(
            matches!(s.render(&spec), Err(CoreError::Invalid(_))),
            "size {w:?}x{h:?}"
        );
    }
}

#[test]
fn render_maximum_width_is_accepted() {
    let (mut s, _) = open_model(&base());
    let spec = RenderSpec {
        width: Some(4096),
        height: Some(1),
        ..Default::default()
    };
    let img = s.render(&spec).expect("4096 wide is in range");
    assert_eq!((img.width, img.height), (4096, 1));
}

#[test]
fn render_unresolved_highlight_is_invalid() {
    let (mut s, _) = open_model(&base());
    for bad in ["#99999999", "not-a-guid"] {
        let spec = RenderSpec {
            highlight: vec![bad.into()],
            ..Default::default()
        };
        assert!(
            matches!(s.render(&spec), Err(CoreError::Invalid(_))),
            "highlight {bad}"
        );
    }
}

#[test]
fn render_focus_without_mesh_is_invalid() {
    // A storey has no mesh, so focusing only on it leaves no region.
    let (mut s, _) = open_model(&base());
    let storey = s.summary().storeys[0].global_id.clone();
    let spec = RenderSpec {
        focus: vec![storey],
        ..Default::default()
    };
    assert!(matches!(s.render(&spec), Err(CoreError::Invalid(_))));
}

#[test]
fn render_focus_on_element_succeeds() {
    let (mut s, _) = open_model(&base());
    let id = find(&s, "IfcColumn", "C-L2-0-0").id;
    let spec = RenderSpec {
        width: Some(200),
        height: Some(150),
        focus: vec![format!("#{id}")],
        ..Default::default()
    };
    let img = s.render(&spec).expect("focus render");
    assert_eq!((img.width, img.height), (200, 150));
}

// ---------------------------------------------------------------- apply / undo / redo / save

#[test]
fn apply_set_name_changes_row_and_reports_changeset() {
    let (mut s, _) = open_model(&base());
    let id = find(&s, "IfcColumn", "C-L1-0-0").id;
    let cs = s
        .apply(&[EditOp::SetName {
            id,
            value: Some("Renamed".into()),
        }])
        .expect("apply");
    assert_eq!(cs.modified, vec![id]);
    assert!(cs.added.is_empty());
    assert!(cs.removed.is_empty());
    assert_eq!(s.row(id).unwrap().name.as_deref(), Some("Renamed"));
    assert_eq!(s.undo_depth(), 1);
    assert_eq!(s.redo_depth(), 0);
}

#[test]
fn move_changeset_lists_are_sorted_and_disjoint() {
    let (mut s, _) = open_model(&base());
    let id = find(&s, "IfcColumn", "C-L1-0-0").id;
    let cs = s
        .apply(&[EditOp::Move {
            id,
            delta: [1.0, 0.0, 0.0],
        }])
        .expect("move");
    assert!(!(cs.added.is_empty() && cs.modified.is_empty()));
    assert!(is_sorted_disjoint(&cs.added, &cs.modified));
    assert!(cs.removed.is_empty());
}

#[test]
fn undo_restores_and_redo_reapplies() {
    let (mut s, _) = open_model(&base());
    let id = find(&s, "IfcBeam", "B-L1-1").id;
    let original = s.row(id).unwrap().name;
    s.apply(&[EditOp::SetName {
        id,
        value: Some("Edited".into()),
    }])
    .unwrap();
    let undo = s.undo().expect("undo");
    assert_eq!(undo.modified, vec![id]);
    assert_eq!(s.row(id).unwrap().name, original);
    assert_eq!((s.undo_depth(), s.redo_depth()), (0, 1));
    s.redo().expect("redo");
    assert_eq!(s.row(id).unwrap().name.as_deref(), Some("Edited"));
    assert_eq!((s.undo_depth(), s.redo_depth()), (1, 0));
}

#[test]
fn undo_and_redo_on_empty_history_are_none() {
    let (mut s, _) = open_model(&base());
    assert!(s.undo().is_none());
    assert!(s.redo().is_none());
    assert_eq!((s.undo_depth(), s.redo_depth()), (0, 0));
}

#[test]
fn new_apply_clears_redo_history() {
    let (mut s, _) = open_model(&base());
    let id = find(&s, "IfcBeam", "B-L1-1").id;
    s.apply(&[EditOp::SetName {
        id,
        value: Some("A".into()),
    }])
    .unwrap();
    s.undo().unwrap();
    assert_eq!(s.redo_depth(), 1);
    s.apply(&[EditOp::SetName {
        id,
        value: Some("B".into()),
    }])
    .unwrap();
    assert_eq!(s.redo_depth(), 0);
    assert!(s.redo().is_none());
}

#[test]
fn apply_empty_ops_records_nothing() {
    let (mut s, _) = open_model(&base());
    let cs = s.apply(&[]).expect("empty apply");
    assert!(cs.added.is_empty() && cs.modified.is_empty() && cs.removed.is_empty());
    assert_eq!(s.undo_depth(), 0);
}

#[test]
fn apply_is_atomic_on_failure() {
    // Second op targets a missing id: nothing is applied and no history is recorded.
    let (mut s, _) = open_model(&base());
    let id = find(&s, "IfcBeam", "B-L1-1").id;
    let before = s.row(id).unwrap();
    let res = s.apply(&[
        EditOp::SetName {
            id,
            value: Some("Changed".into()),
        },
        EditOp::SetName {
            id: 987_654_321,
            value: Some("Nope".into()),
        },
    ]);
    assert!(matches!(res, Err(CoreError::Edit(EditError::NotFound(_)))));
    assert_eq!(s.row(id).unwrap(), before);
    assert_eq!(s.undo_depth(), 0);
}

#[test]
fn apply_to_unrooted_entity_is_not_rooted_error() {
    // A cartesian point has no GlobalId.
    let (mut s, _) = open_model(&base());
    let pt = s.file().of_type("IFCCARTESIANPOINT")[0].id;
    let res = s.apply(&[EditOp::SetName {
        id: pt,
        value: Some("x".into()),
    }]);
    assert!(matches!(res, Err(CoreError::Edit(EditError::NotRooted(_)))));
}

#[test]
fn apply_delete_removes_element_and_undo_restores_it() {
    let (mut s, sum) = open_model(&base());
    let id = find(&s, "IfcColumn", "C-L2-3-2").id;
    let cs = s.apply(&[EditOp::Delete { id }]).expect("delete");
    assert!(cs.removed.contains(&id));
    assert!(s.row(id).is_none());
    assert_eq!(s.summary().elements, element_total(&sum) - 1);
    s.undo().expect("undo delete");
    assert!(s.row(id).is_some());
    assert_eq!(s.summary().elements, element_total(&sum));
}

#[test]
fn apply_set_property_updates_existing_value() {
    let (mut s, _) = open_model(&base());
    let id = find(&s, "IfcWall", "W-L1-S").id;
    s.apply(&[EditOp::SetProperty {
        id,
        pset: "Pset_WallCommon".into(),
        name: "FireRating".into(),
        value: PropertyValue::Text("90".into()),
    }])
    .expect("set property");
    let d = s.details(id).unwrap();
    assert_eq!(
        prop(&d, "Pset_WallCommon", "FireRating"),
        Some(PropValue::Text("90".into()))
    );
    s.undo().unwrap();
    let d = s.details(id).unwrap();
    assert_eq!(
        prop(&d, "Pset_WallCommon", "FireRating"),
        Some(PropValue::Text("60".into()))
    );
}

#[test]
fn apply_set_property_creates_missing_set() {
    let (mut s, _) = open_model(&base());
    let id = find(&s, "IfcColumn", "C-L1-0-0").id;
    s.apply(&[EditOp::SetProperty {
        id,
        pset: "Pset_Custom".into(),
        name: "Level".into(),
        value: PropertyValue::Int(3),
    }])
    .expect("set property");
    let d = s.details(id).unwrap();
    assert_eq!(prop(&d, "Pset_Custom", "Level"), Some(PropValue::Int(3)));
}

#[test]
fn apply_remove_property_drops_it_from_details() {
    let (mut s, _) = open_model(&base());
    let id = find(&s, "IfcWall", "W-L2-N").id;
    s.apply(&[EditOp::RemoveProperty {
        id,
        pset: "Pset_WallCommon".into(),
        name: "IsExternal".into(),
    }])
    .expect("remove property");
    let d = s.details(id).unwrap();
    assert!(prop(&d, "Pset_WallCommon", "IsExternal").is_none());
    assert!(prop(&d, "Pset_WallCommon", "FireRating").is_some());
}

#[test]
fn save_round_trip_reopens_with_edit_applied() {
    // Save after an edit; the saved file re-opens with the edit, and save does not set path().
    let (mut s, sum) = open_model(&base());
    let id = find(&s, "IfcBeam", "B-L2-3").id;
    s.apply(&[EditOp::SetName {
        id,
        value: Some("Saved Beam".into()),
    }])
    .unwrap();
    let p = tmp("roundtrip");
    s.save(&p).expect("save");
    assert!(s.path().is_none());
    let mut reopened = Session::open(&p).expect("reopen saved file");
    assert_eq!(
        reopened.row(id).unwrap().name.as_deref(),
        Some("Saved Beam")
    );
    assert_eq!(reopened.summary().elements, element_total(&sum));
    assert_eq!(reopened.undo_depth(), 0);
    let _ = std::fs::remove_file(&p);
}

// ---------------------------------------------------------------- MCP tools

#[test]
fn mcp_tool_list_has_four_tools_with_described_schemas() {
    let t = PlumbTools::new(open_model(&base()).0);
    let tools = t.tools();
    let mut names: Vec<&str> = tools.iter().map(|d| d.name.as_str()).collect();
    names.sort();
    assert_eq!(names, vec!["clash", "edit", "query", "render"]);
    for d in &tools {
        assert_eq!(d.input_schema["type"], "object", "{}", d.name);
        if let Some(props) = d.input_schema["properties"].as_object() {
            for (k, v) in props {
                assert!(
                    v.get("description").is_some(),
                    "{}.{} lacks a description",
                    d.name,
                    k
                );
            }
        }
    }
}

#[test]
fn mcp_server_identity() {
    let t = PlumbTools::new(open_model(&base()).0);
    assert_eq!(t.server_name(), "plumb");
    assert_eq!(t.server_version(), env!("CARGO_PKG_VERSION"));
    assert!(t.instructions().is_some_and(|s| !s.trim().is_empty()));
}

#[test]
fn mcp_query_without_arguments_returns_summary() {
    let (s, sum) = open_model(&base());
    let mut t = PlumbTools::new(s);
    let v = json_of(&t.call("query", json!({})));
    assert_eq!(v["schema"], "IFC4");
    assert_eq!(v["elements"], element_total(&sum));
    assert_eq!(v["spatial"], sum.storeys + 2);
    assert_eq!(v["undo_depth"], 0);
}

#[test]
fn mcp_query_element_returns_details() {
    let (s, _) = open_model(&base());
    let id = find(&s, "IfcColumn", "C-L1-0-0").id;
    let gid = find(&s, "IfcColumn", "C-L1-0-0").global_id;
    let mut t = PlumbTools::new(s);
    let v = json_of(&t.call("query", json!({ "element": format!("#{id}") })));
    assert_eq!(v["global_id"], gid.as_str());
    assert_eq!(v["ifc_type"], "IfcColumn");
    assert!(v["property_sets"].is_array());
    let by_gid = json_of(&t.call("query", json!({ "element": gid })));
    assert_eq!(by_gid["ifc_type"], "IfcColumn");
}

#[test]
fn mcp_query_element_errors() {
    let (s, _) = open_model(&base());
    let mut t = PlumbTools::new(s);
    assert!(t.call("query", json!({ "element": "#99999999" })).is_error);
    assert!(t.call("query", json!({ "element": "junk" })).is_error);
}

#[test]
fn mcp_query_element_and_filter_together_is_error() {
    let (s, _) = open_model(&base());
    let id = find(&s, "IfcColumn", "C-L1-0-0").id;
    let mut t = PlumbTools::new(s);
    let r = t.call(
        "query",
        json!({ "element": format!("#{id}"), "filter": { "types": ["IfcColumn"] } }),
    );
    assert!(r.is_error);
}

#[test]
fn mcp_query_filter_reports_count_truncated_and_elements() {
    let (s, sum) = open_model(&base());
    let mut t = PlumbTools::new(s);
    let v = json_of(&t.call(
        "query",
        json!({ "filter": { "types": ["IfcColumn"], "limit": 2 } }),
    ));
    assert_eq!(v["count"], sum.columns);
    assert_eq!(v["truncated"], true);
    assert_eq!(v["elements"].as_array().unwrap().len(), 2);
    let all = json_of(&t.call("query", json!({ "filter": { "types": ["IfcColumn"] } })));
    assert_eq!(all["count"], sum.columns);
    assert_eq!(all["truncated"], false);
    assert_eq!(all["elements"].as_array().unwrap().len(), sum.columns);
}

#[test]
fn mcp_query_filter_default_limit_is_100() {
    // Every element and spatial entry matches an empty filter: 74 + 4 = 78 in base(), so use a
    // larger model with more than 100 matches.
    let big = GenOptions {
        storeys: 3,
        bays_x: 4,
        bays_y: 3,
        ..GenOptions::default()
    };
    let (s, _) = open_model(&big);
    let expected_count = s.search(&Query::default()).len();
    assert!(expected_count > 100);
    let mut t = PlumbTools::new(s);
    let v = json_of(&t.call("query", json!({ "filter": {} })));
    assert_eq!(v["count"], expected_count);
    assert_eq!(v["elements"].as_array().unwrap().len(), 100);
    assert_eq!(v["truncated"], true);
}

#[test]
fn mcp_query_properties_flag_adds_property_sets() {
    let (s, _) = open_model(&base());
    let mut t = PlumbTools::new(s);
    let with = json_of(&t.call(
        "query",
        json!({ "filter": { "types": ["IfcWall"] }, "properties": true }),
    ));
    for row in with["elements"].as_array().unwrap() {
        assert!(row["property_sets"].is_array());
    }
    let without = json_of(&t.call("query", json!({ "filter": { "types": ["IfcWall"] } })));
    for row in without["elements"].as_array().unwrap() {
        assert!(row.get("property_sets").is_none());
    }
}

#[test]
fn mcp_query_filter_by_property_value() {
    let (s, sum) = open_model(&base());
    let mut t = PlumbTools::new(s);
    let v = json_of(&t.call(
        "query",
        json!({ "filter": { "types": ["IfcWall"], "property": { "pset": "Pset_WallCommon", "name": "FireRating", "value": "60" } } }),
    ));
    assert_eq!(v["count"], sum.walls);
}

#[test]
fn mcp_clash_default_limit_is_100() {
    // 5 storeys, 12 x 1 bays, 4 ducts: 5 * ceil(4/2) * (12-1) = 110 clashes; default limit 100.
    let big = GenOptions {
        storeys: 5,
        bays_x: 12,
        bays_y: 1,
        ducts_per_storey: 4,
        ..GenOptions::default()
    };
    let (s, sum) = open_model(&big);
    assert_eq!(sum.expected_duct_beam_clashes, 110);
    let mut t = PlumbTools::new(s);
    let v = json_of(&t.call(
        "clash",
        json!({ "a": { "types": ["IfcDuctSegment"] }, "b": { "types": ["IfcBeam"] } }),
    ));
    assert_eq!(v["total"], 110);
    assert_eq!(v["clashes"].as_array().unwrap().len(), 100);
    assert_eq!(v["set_a"], sum.ducts);
    assert_eq!(v["set_b"], sum.beams);
}

#[test]
fn mcp_clash_explicit_limit_and_row_shape() {
    let (s, _) = open_model(&base());
    let mut t = PlumbTools::new(s);
    let v = json_of(&t.call(
        "clash",
        json!({ "a": { "types": ["IfcDuctSegment"] }, "b": { "types": ["IfcBeam"] }, "limit": 3 }),
    ));
    assert_eq!(v["total"], 4);
    let rows = v["clashes"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0]["kind"], "hard");
    assert_eq!(rows[0]["a"]["ifc_type"], "IfcDuctSegment");
    assert_eq!(rows[0]["b"]["ifc_type"], "IfcBeam");
}

#[test]
fn mcp_render_gives_png_then_exact_text_line() {
    let (s, _) = open_model(&base());
    let n = s.index().elements().len();
    let mut t = PlumbTools::new(s);
    let r = t.call("render", json!({}));
    assert!(!r.is_error);
    assert_eq!(r.content.len(), 2);
    match &r.content[0] {
        Content::Image {
            data_base64,
            mime_type,
        } => {
            assert_eq!(mime_type, "image/png");
            let bytes = base64::engine::general_purpose::STANDARD
                .decode(data_base64)
                .expect("base64");
            assert_eq!(&bytes[..8], &[137, 80, 78, 71, 13, 10, 26, 10]);
            assert_eq!(u32::from_be_bytes(bytes[16..20].try_into().unwrap()), 800);
            assert_eq!(u32::from_be_bytes(bytes[20..24].try_into().unwrap()), 600);
        }
        other => panic!("expected an image first, got {other:?}"),
    }
    assert_eq!(
        r.content[1],
        Content::Text(format!("iso 800x600, {n} elements, 0 highlighted"))
    );
}

#[test]
fn mcp_render_text_line_with_view_and_highlight() {
    let (s, _) = open_model(&base());
    let n = s.index().elements().len();
    let id = find(&s, "IfcBeam", "B-L1-1").id;
    let mut t = PlumbTools::new(s);
    let r = t.call(
        "render",
        json!({ "view": "top", "width": 320, "height": 200, "highlight": [format!("#{id}")] }),
    );
    assert!(!r.is_error);
    assert_eq!(
        r.content[1],
        Content::Text(format!("top 320x200, {n} elements, 1 highlighted"))
    );
}

#[test]
fn mcp_render_bad_arguments_are_errors() {
    let (s, _) = open_model(&base());
    let mut t = PlumbTools::new(s);
    assert!(t.call("render", json!({ "view": "sideways" })).is_error);
    assert!(t.call("render", json!({ "width": 0 })).is_error);
    assert!(t.call("render", json!({ "width": 5000 })).is_error);
    assert!(
        t.call("render", json!({ "highlight": ["#99999999"] }))
            .is_error
    );
    assert!(t.call("render", json!({ "width": "wide" })).is_error);
}

#[test]
fn mcp_edit_ops_return_changeset_and_preview_image() {
    let (s, _) = open_model(&base());
    let id = find(&s, "IfcColumn", "C-L1-0-0").id;
    let mut t = PlumbTools::new(s);
    let r = t.call(
        "edit",
        json!({ "ops": [{ "op": "set_name", "id": id, "value": "Renamed" }] }),
    );
    assert!(!r.is_error);
    assert_eq!(r.content.len(), 2);
    let v = json_of(&r);
    assert_eq!(v["undo_depth"], 1);
    assert_eq!(v["redo_depth"], 0);
    assert_eq!(v["changeset"]["modified"], json!([id]));
    match &r.content[1] {
        Content::Image { mime_type, .. } => assert_eq!(mime_type, "image/png"),
        other => panic!("expected preview image, got {other:?}"),
    }
}

#[test]
fn mcp_edit_preview_false_has_only_text() {
    let (s, _) = open_model(&base());
    let id = find(&s, "IfcColumn", "C-L1-0-0").id;
    let mut t = PlumbTools::new(s);
    let r = t.call(
        "edit",
        json!({ "ops": [{ "op": "set_name", "id": id, "value": "X" }], "preview": false }),
    );
    assert!(!r.is_error);
    assert_eq!(r.content.len(), 1);
}

#[test]
fn mcp_edit_preview_without_meshed_elements_has_no_image() {
    // A storey is not an element and has no mesh: no preview image.
    let (s, _) = open_model(&base());
    let storey = s.index().storeys()[0].id;
    let mut t = PlumbTools::new(s);
    let r = t.call(
        "edit",
        json!({ "ops": [{ "op": "set_name", "id": storey, "value": "Ground" }] }),
    );
    assert!(!r.is_error);
    assert_eq!(r.content.len(), 1);
}

#[test]
fn mcp_edit_move_previews_the_moved_element() {
    let (s, _) = open_model(&base());
    let id = find(&s, "IfcColumn", "C-L1-1-1").id;
    let mut t = PlumbTools::new(s);
    let r = t.call(
        "edit",
        json!({ "ops": [{ "op": "move", "id": id, "delta": [1000.0, 0.0, 0.0] }] }),
    );
    assert!(!r.is_error);
    assert_eq!(r.content.len(), 2);
}

#[test]
fn mcp_edit_undo_and_redo_cycle() {
    let (s, _) = open_model(&base());
    let id = find(&s, "IfcColumn", "C-L1-0-0").id;
    let mut t = PlumbTools::new(s);
    assert!(
        !t.call(
            "edit",
            json!({ "ops": [{ "op": "set_name", "id": id, "value": "New" }] })
        )
        .is_error
    );
    let undo = t.call("edit", json!({ "undo": true }));
    let uv = json_of(&undo);
    assert_eq!(
        (uv["undo_depth"].as_u64(), uv["redo_depth"].as_u64()),
        (Some(0), Some(1))
    );
    assert_eq!(undo.content.len(), 2, "undo previews the restored element");
    assert!(
        t.call("edit", json!({ "undo": true })).is_error,
        "nothing left to undo"
    );
    let redo = t.call("edit", json!({ "redo": true }));
    let rv = json_of(&redo);
    assert_eq!(
        (rv["undo_depth"].as_u64(), rv["redo_depth"].as_u64()),
        (Some(1), Some(0))
    );
    assert!(
        t.call("edit", json!({ "redo": true })).is_error,
        "nothing left to redo"
    );
    assert_eq!(t.session().row(id).unwrap().name.as_deref(), Some("New"));
}

#[test]
fn mcp_edit_save_writes_file_that_reopens() {
    let (s, sum) = open_model(&base());
    let id = find(&s, "IfcColumn", "C-L1-0-0").id;
    let mut t = PlumbTools::new(s);
    assert!(
        !t.call(
            "edit",
            json!({ "ops": [{ "op": "set_name", "id": id, "value": "Saved" }] })
        )
        .is_error
    );
    let p = tmp("mcp_save");
    let ps = p.to_str().unwrap().to_string();
    let r = t.call("edit", json!({ "save": ps }));
    assert!(!r.is_error);
    let v = json_of(&r);
    assert_eq!(v["saved"], ps.as_str());
    let size = std::fs::metadata(&p).expect("saved file exists").len();
    assert_eq!(v["bytes"].as_u64(), Some(size));
    let mut reopened = Session::open(&p).expect("reopen");
    assert_eq!(reopened.row(id).unwrap().name.as_deref(), Some("Saved"));
    assert_eq!(reopened.summary().elements, element_total(&sum));
    let _ = std::fs::remove_file(&p);
}

#[test]
fn mcp_edit_errors_leave_state_unchanged() {
    let (s, _) = open_model(&base());
    let id = find(&s, "IfcColumn", "C-L1-0-0").id;
    let mut t = PlumbTools::new(s);
    // Both ops and undo given.
    assert!(t.call("edit", json!({ "ops": [], "undo": true })).is_error);
    // No action given.
    assert!(t.call("edit", json!({})).is_error);
    // Nothing to undo or redo on a fresh session.
    assert!(t.call("edit", json!({ "undo": true })).is_error);
    assert!(t.call("edit", json!({ "redo": true })).is_error);
    // Unknown element in an op.
    assert!(
        t.call(
            "edit",
            json!({ "ops": [{ "op": "set_name", "id": 987654321, "value": "x" }] })
        )
        .is_error
    );
    // Unknown op name.
    assert!(
        t.call("edit", json!({ "ops": [{ "op": "explode", "id": id }] }))
            .is_error
    );
    assert_eq!(t.session().undo_depth(), 0);
    assert_eq!(t.session().redo_depth(), 0);
}
