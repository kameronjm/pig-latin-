//! Session tests on generated models: open, resolve, rows, search, details, mesh cache, bounds,
//! summary, clash, render, edit history and save.

use plumb_core::{
    ClashKind, ClashSpec, CoreError, EditOp, PropValue, PropertyValue, Query, RenderSpec, Session,
};
use plumb_gen::{generate, GenOptions, GenSummary};
use plumb_step::StepFile;

const EPS: f64 = 1e-6;

fn session_for(opts: &GenOptions) -> (Session, GenSummary) {
    let (text, summary) = generate(opts);
    let session = Session::from_bytes(text.as_bytes()).expect("generated file parses");
    (session, summary)
}

fn default_session() -> (Session, GenSummary) {
    session_for(&GenOptions::default())
}

fn query_types(types: &[&str]) -> Query {
    Query {
        types: types.iter().map(|t| t.to_string()).collect(),
        ..Query::default()
    }
}

fn query_name(name: &str) -> Query {
    Query {
        name: Some(name.to_string()),
        ..Query::default()
    }
}

fn first_id(session: &Session, query: &Query) -> u64 {
    let rows = session.search(query);
    assert!(!rows.is_empty(), "no element matches {query:?}");
    rows[0].id
}

fn clash_spec(a: &[&str], b: Option<&[&str]>) -> ClashSpec {
    ClashSpec {
        a: query_types(a),
        b: b.map(query_types),
        ..ClashSpec::default()
    }
}

fn assert_close(actual: f64, expected: f64, what: &str) {
    assert!(
        (actual - expected).abs() <= EPS,
        "{what}: expected {expected}, got {actual}"
    );
}

/// Checks the PNG signature and returns (width, height) from the IHDR chunk.
fn png_size(bytes: &[u8]) -> (u32, u32) {
    assert_eq!(
        &bytes[..8],
        &[137, 80, 78, 71, 13, 10, 26, 10],
        "PNG signature"
    );
    assert_eq!(&bytes[12..16], b"IHDR", "IHDR chunk");
    let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    (w, h)
}

fn expected_element_count(summary: &GenSummary) -> usize {
    summary.columns + summary.beams + summary.slabs + summary.walls + summary.doors + summary.ducts
}

// ---------------------------------------------------------------------------------------------
// Open, path and construction
// ---------------------------------------------------------------------------------------------

#[test]
fn from_bytes_has_no_path() {
    let (session, _) = default_session();
    assert!(session.path().is_none());
}

#[test]
fn open_remembers_path_and_reads_file() {
    let (text, summary) = generate(&GenOptions::default());
    let dir = std::env::temp_dir();
    let path = dir.join(format!("plumb_core_open_{}.ifc", std::process::id()));
    std::fs::write(&path, text.as_bytes()).expect("write temp file");
    let mut session = Session::open(&path).expect("open");
    assert_eq!(session.path(), Some(path.as_path()));
    let summary_now = session.summary();
    assert_eq!(summary_now.elements, expected_element_count(&summary));
    assert_eq!(summary_now.entities, summary.entities);
    assert_eq!(summary_now.path.as_deref(), path.to_str());
    std::fs::remove_file(&path).ok();
}

#[test]
fn open_missing_file_is_io_error() {
    let path = std::env::temp_dir().join("plumb_core_definitely_missing_file.ifc");
    let Err(err) = Session::open(&path) else {
        panic!("a missing file must fail to open");
    };
    assert!(
        matches!(err, CoreError::Step(_) | CoreError::Io(_)),
        "{err:?}"
    );
}

#[test]
fn from_bytes_rejects_garbage_with_step_error() {
    let Err(err) = Session::from_bytes(b"this is not step") else {
        panic!("garbage must fail to parse");
    };
    assert!(matches!(err, CoreError::Step(_)), "{err:?}");
}

#[test]
fn from_bytes_empty_input_is_error() {
    assert!(Session::from_bytes(b"").is_err());
}

#[test]
fn from_file_wraps_parsed_file_without_path() {
    let (text, summary) = generate(&GenOptions::default());
    let file = StepFile::parse(text.as_bytes()).expect("parse");
    let mut session = Session::from_file(file);
    assert!(session.path().is_none());
    assert_eq!(session.summary().entities, summary.entities);
}

#[test]
fn empty_model_summary_and_render() {
    let mut session = Session::from_file(StepFile::new("IFC4"));
    let summary = session.summary();
    assert_eq!(summary.elements, 0);
    assert_eq!(summary.spatial, 0);
    assert_eq!(summary.entities, 0, "header entities are not data");
    assert!(summary.bounds.is_none());
    assert!(summary.storeys.is_empty());
    let image = session
        .render(&RenderSpec::default())
        .expect("empty model renders");
    assert_eq!((image.width, image.height), (800, 600));
    assert!(image.pixels.iter().all(|&b| b == 255), "background only");
    assert!(session.bounds().is_none());
}

// ---------------------------------------------------------------------------------------------
// Index, summary and resolve
// ---------------------------------------------------------------------------------------------

#[test]
fn summary_matches_generator_summary() {
    let (mut session, summary) = default_session();
    let model = session.summary();
    assert_eq!(model.schema, "IFC4");
    assert_eq!(model.elements, expected_element_count(&summary));
    assert_eq!(
        model.spatial,
        summary.storeys + 2,
        "site, building and storeys"
    );
    assert_eq!(model.storeys.len(), summary.storeys);
    assert_close(model.length_unit_scale, 0.001, "millimetre unit");
    assert_eq!(model.undo_depth, 0);
    assert_eq!(model.redo_depth, 0);
    let ducts = model
        .counts_by_type
        .iter()
        .find(|(name, _)| name == "IfcDuctSegment")
        .map(|(_, n)| *n);
    assert_eq!(ducts, Some(summary.ducts));
    let columns = model
        .counts_by_type
        .iter()
        .find(|(name, _)| name == "IfcColumn")
        .map(|(_, n)| *n);
    assert_eq!(columns, Some(summary.columns));
}

#[test]
fn summary_bounds_equal_model_extents() {
    let opts = GenOptions::default();
    let (mut session, _) = session_for(&opts);
    let bounds = session.summary().bounds.expect("model has geometry");
    let x = opts.bays_x as f64 * opts.bay_size;
    let y = opts.bays_y as f64 * opts.bay_size;
    let top = opts.storeys as f64 * opts.storey_height - 0.25;
    assert_close(bounds.min[0], -0.4, "min x");
    assert_close(bounds.min[1], -0.4, "min y");
    assert_close(bounds.min[2], -0.25, "min z");
    assert_close(bounds.max[0], x + 0.4, "max x");
    assert_close(bounds.max[1], y + 0.4, "max y");
    assert_close(bounds.max[2], top, "max z");
}

#[test]
fn bounds_helper_matches_summary_bounds() {
    let (mut session, _) = default_session();
    let from_summary = session.summary().bounds;
    assert_eq!(session.bounds(), from_summary);
}

#[test]
fn resolve_accepts_hash_id_bare_id_and_global_id() {
    let (session, _) = default_session();
    let wall = first_id(&session, &query_name("W-L1-S"));
    let row = session.row(wall).expect("row");
    assert_eq!(session.resolve(&format!("#{wall}")), Some(wall));
    assert_eq!(session.resolve(&wall.to_string()), Some(wall));
    assert_eq!(session.resolve(&row.global_id), Some(wall));
}

#[test]
fn resolve_trims_whitespace() {
    let (session, _) = default_session();
    let wall = first_id(&session, &query_name("W-L1-N"));
    let guid = session.row(wall).unwrap().global_id;
    assert_eq!(session.resolve(&format!("  #{wall}\t")), Some(wall));
    assert_eq!(session.resolve(&format!("\n{guid} ")), Some(wall));
}

#[test]
fn resolve_rejects_unknown_and_malformed_references() {
    let (session, _) = default_session();
    assert_eq!(session.resolve("#999999999"), None);
    assert_eq!(session.resolve("999999999"), None);
    assert_eq!(session.resolve("abc"), None);
    assert_eq!(session.resolve("#"), None);
    assert_eq!(session.resolve(""), None);
    assert_eq!(session.resolve("   "), None);
    assert_eq!(session.resolve("#99999999999999999999999999"), None);
    assert_eq!(session.resolve("#-3"), None);
}

#[test]
fn resolve_spatial_entry_by_id() {
    let (session, _) = default_session();
    let site = first_id(&session, &query_types(&["IfcSite"]));
    assert_eq!(session.resolve(&format!("#{site}")), Some(site));
    assert!(session.row(site).is_some());
}

#[test]
fn row_carries_storey_name_and_type() {
    let (session, _) = default_session();
    let wall = first_id(&session, &query_name("W-L2-E"));
    let row = session.row(wall).expect("row");
    assert_eq!(row.ifc_type, "IfcWall");
    assert_eq!(row.name.as_deref(), Some("W-L2-E"));
    assert_eq!(row.storey.as_deref(), Some("Level 2"));
}

#[test]
fn row_is_none_for_non_entities() {
    let (session, _) = default_session();
    assert!(session.row(0).is_none());
    assert!(session.row(u64::MAX).is_none());
}

#[test]
fn search_by_type_counts_match_generator() {
    let (session, summary) = default_session();
    assert_eq!(
        session.search(&query_types(&["IfcWall"])).len(),
        summary.walls
    );
    assert_eq!(
        session.search(&query_types(&["IfcBeam"])).len(),
        summary.beams
    );
    assert_eq!(
        session.search(&query_types(&["IfcDoor"])).len(),
        summary.doors
    );
    assert_eq!(
        session.search(&query_types(&["IfcDuctSegment"])).len(),
        summary.ducts
    );
}

#[test]
fn search_by_storey_name_and_limit() {
    let (session, summary) = default_session();
    let query = Query {
        storey: Some("level 2".to_string()),
        ..Query::default()
    };
    let rows = session.search(&query);
    assert!(rows.iter().all(|r| r.storey.as_deref() == Some("Level 2")));
    // The storey entry is its own storey, so it is listed with the 59 elements of level 2.
    let storeys = rows
        .iter()
        .filter(|r| r.ifc_type == "IfcBuildingStorey")
        .count();
    assert_eq!(storeys, 1);
    assert_eq!(
        rows.len() - storeys,
        expected_element_count(&summary) / summary.storeys
    );

    let limited = session.search(&Query {
        limit: Some(5),
        ..Query::default()
    });
    assert_eq!(limited.len(), 5);
}

#[test]
fn search_by_property_value() {
    let (session, summary) = default_session();
    let query = Query {
        property: Some(plumb_core::PropertyFilter {
            pset: Some("Pset_WallCommon".to_string()),
            name: "FireRating".to_string(),
            value: Some("60".to_string()),
        }),
        ..Query::default()
    };
    assert_eq!(session.search(&query).len(), summary.walls);
}

#[test]
fn search_by_global_id() {
    let (session, _) = default_session();
    let column = first_id(&session, &query_name("C-L3-2-1"));
    let guid = session.row(column).unwrap().global_id;
    let rows = session.search(&Query {
        global_ids: vec![guid.clone()],
        ..Query::default()
    });
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].global_id, guid);
}

#[test]
fn search_results_in_id_order() {
    let (session, _) = default_session();
    let rows = session.search(&query_types(&["IfcBeam"]));
    assert!(rows.windows(2).all(|w| w[0].id < w[1].id));
}

// ---------------------------------------------------------------------------------------------
// Details, meshes and the cache
// ---------------------------------------------------------------------------------------------

#[test]
fn details_include_property_sets_and_bounds() {
    let (mut session, _) = default_session();
    let wall = first_id(&session, &query_name("W-L1-S"));
    let details = session.details(wall).expect("details");
    assert_eq!(details.row.id, wall);
    let pset = details
        .property_sets
        .iter()
        .find(|p| p.name == "Pset_WallCommon")
        .expect("wall property set");
    assert!(!pset.from_type);
    assert!(pset
        .properties
        .iter()
        .any(|(name, value)| name == "IsExternal" && *value == PropValue::Bool(true)));
    assert!(pset
        .properties
        .iter()
        .any(|(name, value)| name == "FireRating" && *value == PropValue::Text("60".into())));
    let b = details.bounds.expect("bounds");
    let x = 24.0;
    assert_close(b.min[0], -0.4, "wall min x");
    assert_close(b.min[1], -0.4, "wall min y");
    assert_close(b.min[2], 0.0, "wall min z");
    assert_close(b.max[0], x + 0.4, "wall max x");
    assert_close(b.max[1], -0.2, "wall max y");
    assert_close(b.max[2], 3.25, "wall max z");
}

#[test]
fn details_of_unknown_id_is_none() {
    let (mut session, _) = default_session();
    assert!(session.details(999_999).is_none());
}

#[test]
fn details_of_spatial_entry_has_no_geometry() {
    let (mut session, _) = default_session();
    let site = first_id(&session, &query_types(&["IfcSite"]));
    let details = session.details(site).expect("spatial row");
    assert!(details.bounds.is_none());
    assert!(details.property_sets.is_empty());
}

#[test]
fn mesh_of_column_has_expected_box() {
    let opts = GenOptions::default();
    let (mut session, _) = session_for(&opts);
    let column = first_id(&session, &query_name("C-L1-0-0"));
    let mesh = session.mesh(column).expect("column mesh");
    let aabb = mesh.aabb();
    assert_close(aabb.min[0], -0.2, "column min x");
    assert_close(aabb.max[0], 0.2, "column max x");
    assert_close(aabb.min[2], 0.0, "column min z");
    assert_close(aabb.max[2], opts.storey_height - 0.75, "column max z");
    assert!(mesh.volume() > 0.0);
}

#[test]
fn mesh_of_unknown_id_is_none() {
    let (mut session, _) = default_session();
    assert!(session.mesh(123_456_789).is_none());
}

#[test]
fn mesh_cache_is_dropped_after_edit() {
    let (mut session, _) = default_session();
    let column = first_id(&session, &query_name("C-L1-1-1"));
    let before = session.mesh(column).expect("mesh").aabb();
    session
        .apply(&[EditOp::Move {
            id: column,
            delta: [1000.0, 0.0, 0.0],
        }])
        .expect("move");
    let after = session.mesh(column).expect("mesh after move").aabb();
    assert_close(after.min[0] - before.min[0], 1.0, "moved min x");
    assert_close(after.max[0] - before.max[0], 1.0, "moved max x");
}

#[test]
fn mesh_is_stable_between_calls() {
    let (mut session, _) = default_session();
    let beam = first_id(&session, &query_name("B-L1-1"));
    let first = session.mesh(beam).expect("mesh").clone();
    let second = session.mesh(beam).expect("mesh").clone();
    assert_eq!(first, second);
}

// ---------------------------------------------------------------------------------------------
// Clash
// ---------------------------------------------------------------------------------------------

#[test]
fn clash_ducts_against_beams_finds_expected_count() {
    let (mut session, summary) = default_session();
    let report = session.clash(&clash_spec(&["IfcDuctSegment"], Some(&["IfcBeam"])));
    assert_eq!(report.set_a, summary.ducts);
    assert_eq!(report.set_b, summary.beams);
    assert_eq!(report.total, summary.expected_duct_beam_clashes);
    assert_eq!(report.clashes.len(), report.total);
    for clash in &report.clashes {
        assert_eq!(clash.a.ifc_type, "IfcDuctSegment");
        assert_eq!(clash.b.ifc_type, "IfcBeam");
        assert_eq!(clash.kind, ClashKind::Hard);
        assert_eq!(clash.distance, 0.0);
    }
}

#[test]
fn clash_expected_count_for_several_option_sets() {
    let cases = [
        GenOptions {
            storeys: 1,
            bays_x: 2,
            bays_y: 2,
            ducts_per_storey: 1,
            ..GenOptions::default()
        },
        GenOptions {
            storeys: 2,
            bays_x: 5,
            bays_y: 3,
            ducts_per_storey: 4,
            ..GenOptions::default()
        },
        GenOptions {
            storeys: 2,
            bays_x: 3,
            bays_y: 2,
            ducts_per_storey: 3,
            millimetres: false,
            ..GenOptions::default()
        },
    ];
    for opts in cases {
        let (mut session, summary) = session_for(&opts);
        let report = session.clash(&clash_spec(&["IfcDuctSegment"], Some(&["IfcBeam"])));
        assert_eq!(
            report.total, summary.expected_duct_beam_clashes,
            "options {opts:?}"
        );
    }
}

#[test]
fn clash_without_clashing_ducts_is_empty() {
    let opts = GenOptions {
        clash_ducts: false,
        ..GenOptions::default()
    };
    let (mut session, summary) = session_for(&opts);
    assert_eq!(summary.expected_duct_beam_clashes, 0);
    let report = session.clash(&clash_spec(&["IfcDuctSegment"], Some(&["IfcBeam"])));
    assert_eq!(report.total, 0);
}

#[test]
fn clash_clearance_reports_gap_between_ducts_and_beams() {
    let opts = GenOptions {
        clash_ducts: false,
        ..GenOptions::default()
    };
    let (mut session, summary) = session_for(&opts);
    let spec = ClashSpec {
        clearance: Some(0.2),
        ..clash_spec(&["IfcDuctSegment"], Some(&["IfcBeam"]))
    };
    let report = session.clash(&spec);
    // Each duct passes under the three inner y-direction beams of its storey.
    let expected = summary.ducts * (opts.bays_x as usize - 1);
    assert_eq!(report.total, expected);
    for clash in &report.clashes {
        assert_eq!(clash.kind, ClashKind::Clearance);
        assert!(
            (clash.distance - 0.10).abs() < 1e-3,
            "gap {} is not 0.10",
            clash.distance
        );
    }
}

#[test]
fn clash_tolerance_filters_small_overlaps() {
    let (mut session, _) = default_session();
    let mut spec = clash_spec(&["IfcDuctSegment"], Some(&["IfcBeam"]));
    spec.tolerance = 0.15;
    assert_eq!(session.clash(&spec).total, 9);
    // The smallest intersection extent of a duct and a beam is 0.3 m (x and z).
    spec.tolerance = 0.29;
    assert_eq!(session.clash(&spec).total, 9);
    spec.tolerance = 0.31;
    let report = session.clash(&spec);
    assert_eq!(
        report.total, 0,
        "no overlap reaches 0.31 m in every direction"
    );
    assert!(report.clashes.is_empty());
}

#[test]
fn clash_limit_truncates_but_not_total() {
    let (mut session, summary) = default_session();
    let spec = ClashSpec {
        limit: Some(2),
        ..clash_spec(&["IfcDuctSegment"], Some(&["IfcBeam"]))
    };
    let report = session.clash(&spec);
    assert_eq!(report.total, summary.expected_duct_beam_clashes);
    assert_eq!(report.clashes.len(), 2);

    let none = session.clash(&ClashSpec {
        limit: Some(0),
        ..clash_spec(&["IfcDuctSegment"], Some(&["IfcBeam"]))
    });
    assert_eq!(none.total, summary.expected_duct_beam_clashes);
    assert!(none.clashes.is_empty());
}

#[test]
fn clash_doors_never_clash_with_host_walls() {
    let (mut session, _) = default_session();
    let report = session.clash(&clash_spec(&["IfcDoor"], Some(&["IfcWall"])));
    assert_eq!(report.set_a, 3);
    assert_eq!(report.set_b, 12);
    assert_eq!(report.total, 0);
}

#[test]
fn clash_single_set_without_b_has_empty_set_b() {
    let (mut session, _) = default_session();
    let report = session.clash(&clash_spec(&["IfcDuctSegment"], None));
    assert_eq!(report.set_b, 0);
    assert_eq!(report.total, 0, "ducts do not touch each other");
}

#[test]
fn clash_with_b_matching_nothing_reports_nothing() {
    let (mut session, _) = default_session();
    let report = session.clash(&clash_spec(&["IfcDuctSegment"], Some(&["IfcPipeSegment"])));
    assert_eq!(report.set_b, 0);
    assert_eq!(report.total, 0);
}

#[test]
fn clash_is_deterministic() {
    let (mut session, _) = default_session();
    let spec = clash_spec(&["IfcDuctSegment"], Some(&["IfcBeam"]));
    assert_eq!(session.clash(&spec), session.clash(&spec));
}

#[test]
fn clash_pairs_that_overlap_alike_are_reported_in_id_order() {
    // Every duct goes through its beams in the same way, up to rounding errors (v0.5.0: the worst
    // clash comes first, see spec_v050_worst_first.rs).
    let (mut session, _) = default_session();
    let report = session.clash(&clash_spec(&["IfcDuctSegment"], Some(&["IfcBeam"])));
    let pairs: Vec<(u64, u64)> = report.clashes.iter().map(|c| (c.a.id, c.b.id)).collect();
    let mut sorted = pairs.clone();
    sorted.sort_unstable();
    assert_eq!(pairs, sorted);
}

// ---------------------------------------------------------------------------------------------
// Render
// ---------------------------------------------------------------------------------------------

#[test]
fn render_default_is_800_by_600_png() {
    let (mut session, _) = default_session();
    let image = session.render(&RenderSpec::default()).expect("render");
    assert_eq!((image.width, image.height), (800, 600));
    let png = image.to_png();
    assert_eq!(png_size(&png), (800, 600));
}

#[test]
fn render_is_deterministic() {
    let (mut session, _) = default_session();
    let spec = RenderSpec {
        view: Some("front".into()),
        width: Some(120),
        height: Some(90),
        ..RenderSpec::default()
    };
    let a = session.render(&spec).expect("first");
    let b = session.render(&spec).expect("second");
    assert_eq!(a, b);
}

#[test]
fn render_accepts_every_view_case_insensitively() {
    let (mut session, _) = default_session();
    for view in ["top", "FRONT", "Right", "iso", "ISO", "Top"] {
        let spec = RenderSpec {
            view: Some(view.to_string()),
            width: Some(64),
            height: Some(48),
            ..RenderSpec::default()
        };
        let image = session.render(&spec).expect(view);
        assert_eq!((image.width, image.height), (64, 48));
    }
}

#[test]
fn render_rejects_unknown_view() {
    let (mut session, _) = default_session();
    let spec = RenderSpec {
        view: Some("oblique".into()),
        ..RenderSpec::default()
    };
    assert!(matches!(session.render(&spec), Err(CoreError::Invalid(_))));
}

#[test]
fn render_rejects_sizes_out_of_range() {
    let (mut session, _) = default_session();
    for (w, h) in [(0, 600), (800, 0), (4097, 600), (800, 4097), (0, 0)] {
        let spec = RenderSpec {
            width: Some(w),
            height: Some(h),
            ..RenderSpec::default()
        };
        assert!(
            matches!(session.render(&spec), Err(CoreError::Invalid(_))),
            "{w}x{h} must be rejected"
        );
    }
}

#[test]
fn render_accepts_size_limits() {
    let (mut session, _) = default_session();
    let spec = RenderSpec {
        width: Some(4096),
        height: Some(1),
        ..RenderSpec::default()
    };
    let image = session.render(&spec).expect("4096x1");
    assert_eq!((image.width, image.height), (4096, 1));
}

#[test]
fn render_rejects_unresolved_highlight_and_focus() {
    let (mut session, _) = default_session();
    let bad_highlight = RenderSpec {
        highlight: vec!["#999999999".into()],
        ..RenderSpec::default()
    };
    assert!(matches!(
        session.render(&bad_highlight),
        Err(CoreError::Invalid(_))
    ));
    let bad_focus = RenderSpec {
        focus: vec!["no-such-guid".into()],
        ..RenderSpec::default()
    };
    assert!(matches!(
        session.render(&bad_focus),
        Err(CoreError::Invalid(_))
    ));
}

#[test]
fn render_focus_without_geometry_is_invalid() {
    let (mut session, _) = default_session();
    let site = first_id(&session, &query_types(&["IfcSite"]));
    let spec = RenderSpec {
        focus: vec![format!("#{site}")],
        ..RenderSpec::default()
    };
    assert!(matches!(session.render(&spec), Err(CoreError::Invalid(_))));
}

#[test]
fn render_highlight_changes_pixels() {
    let (mut session, _) = default_session();
    let plain = RenderSpec {
        width: Some(200),
        height: Some(150),
        ..RenderSpec::default()
    };
    // The last duct lies on the top storey, where the iso view can see it.
    let ducts = session.search(&query_types(&["IfcDuctSegment"]));
    let duct = ducts.last().expect("ducts exist").id;
    let highlighted = RenderSpec {
        highlight: vec![format!("#{duct}")],
        ..plain.clone()
    };
    let a = session.render(&plain).expect("plain");
    let b = session.render(&highlighted).expect("highlighted");
    assert_ne!(a.pixels, b.pixels);
    let red = b
        .pixels
        .chunks(3)
        .filter(|p| {
            let (r, g, b) = (u32::from(p[0]), u32::from(p[1]), u32::from(p[2]));
            r > 60 && r > 3 * g && r > 3 * b
        })
        .count();
    assert!(red > 0, "highlight colour present");
}

#[test]
fn render_focus_zooms_in() {
    let (mut session, _) = default_session();
    let wall = first_id(&session, &query_name("W-L1-S"));
    let whole = session
        .render(&RenderSpec {
            width: Some(200),
            height: Some(200),
            ..RenderSpec::default()
        })
        .expect("whole");
    let focused = session
        .render(&RenderSpec {
            width: Some(200),
            height: Some(200),
            focus: vec![format!("#{wall}")],
            ..RenderSpec::default()
        })
        .expect("focused");
    assert_ne!(whole.pixels, focused.pixels);
}

#[test]
fn render_dim_others_defaults_to_highlight_presence() {
    let (mut session, _) = default_session();
    let duct = first_id(&session, &query_types(&["IfcDuctSegment"]));
    let base = RenderSpec {
        width: Some(160),
        height: Some(120),
        highlight: vec![format!("#{duct}")],
        ..RenderSpec::default()
    };
    let implicit = session.render(&base).expect("implicit");
    let explicit = session
        .render(&RenderSpec {
            dim_others: Some(true),
            ..base.clone()
        })
        .expect("explicit");
    let off = session
        .render(&RenderSpec {
            dim_others: Some(false),
            ..base
        })
        .expect("off");
    assert_eq!(implicit, explicit);
    assert_ne!(implicit, off);
}

// ---------------------------------------------------------------------------------------------
// Edits, undo and redo
// ---------------------------------------------------------------------------------------------

#[test]
fn apply_set_name_then_undo_and_redo() {
    let (mut session, _) = default_session();
    let wall = first_id(&session, &query_name("W-L1-W"));
    let before = session.file().clone();
    let changeset = session
        .apply(&[EditOp::SetName {
            id: wall,
            value: Some("West wall".into()),
        }])
        .expect("apply");
    assert_eq!(changeset.modified, vec![wall]);
    assert!(changeset.added.is_empty() && changeset.removed.is_empty());
    assert_eq!(
        session.row(wall).unwrap().name.as_deref(),
        Some("West wall")
    );
    assert_eq!(session.undo_depth(), 1);
    assert_eq!(session.redo_depth(), 0);
    let after = session.file().clone();

    let undone = session.undo().expect("undo");
    assert_eq!(undone.modified, vec![wall]);
    assert_eq!(session.file(), &before, "undo restores the file exactly");
    assert_eq!(session.row(wall).unwrap().name.as_deref(), Some("W-L1-W"));
    assert_eq!(session.redo_depth(), 1);

    session.redo().expect("redo");
    assert_eq!(session.file(), &after, "redo reapplies the edit exactly");
    assert_eq!(session.redo_depth(), 0);
}

#[test]
fn undo_and_redo_without_history_are_none() {
    let (mut session, _) = default_session();
    assert!(session.undo().is_none());
    assert!(session.redo().is_none());
    assert_eq!(session.undo_depth(), 0);
    assert_eq!(session.redo_depth(), 0);
}

#[test]
fn new_apply_clears_redo_history() {
    let (mut session, _) = default_session();
    let wall = first_id(&session, &query_name("W-L1-N"));
    session
        .apply(&[EditOp::SetTag {
            id: wall,
            value: Some("A".into()),
        }])
        .unwrap();
    session.undo().unwrap();
    assert_eq!(session.redo_depth(), 1);
    session
        .apply(&[EditOp::SetTag {
            id: wall,
            value: Some("B".into()),
        }])
        .unwrap();
    assert_eq!(session.redo_depth(), 0);
    assert!(session.redo().is_none());
}

#[test]
fn failing_apply_changes_nothing() {
    let (mut session, _) = default_session();
    let wall = first_id(&session, &query_name("W-L1-S"));
    let before = session.file().clone();
    let result = session.apply(&[
        EditOp::SetName {
            id: wall,
            value: Some("Changed".into()),
        },
        EditOp::SetName {
            id: 999_999,
            value: Some("missing".into()),
        },
    ]);
    let Err(err) = result else {
        panic!("the second op must fail");
    };
    assert!(matches!(err, CoreError::Edit(_)), "{err:?}");
    assert_eq!(session.file(), &before);
    assert_eq!(session.undo_depth(), 0);
}

#[test]
fn apply_empty_ops_returns_empty_changeset() {
    let (mut session, _) = default_session();
    let changeset = session.apply(&[]).expect("empty apply");
    assert!(changeset.added.is_empty());
    assert!(changeset.modified.is_empty());
    assert!(changeset.removed.is_empty());
    assert_eq!(session.undo_depth(), 0);
}

#[test]
fn apply_set_property_is_visible_in_details_and_search() {
    let (mut session, _) = default_session();
    let column = first_id(&session, &query_name("C-L2-0-0"));
    session
        .apply(&[EditOp::SetProperty {
            id: column,
            pset: "Pset_ColumnCommon".into(),
            name: "Reference".into(),
            value: PropertyValue::Text("CR-7".into()),
        }])
        .expect("set property");
    let details = session.details(column).expect("details");
    let pset = details
        .property_sets
        .iter()
        .find(|p| p.name == "Pset_ColumnCommon")
        .expect("pset");
    assert!(pset
        .properties
        .iter()
        .any(|(n, v)| n == "Reference" && *v == PropValue::Text("CR-7".into())));
    let hits = session.search(&Query {
        property: Some(plumb_core::PropertyFilter {
            pset: None,
            name: "Reference".into(),
            value: Some("CR-7".into()),
        }),
        ..Query::default()
    });
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].id, column);
}

#[test]
fn apply_delete_removes_element_from_index() {
    let (mut session, summary) = default_session();
    let door = first_id(&session, &query_name("D-L1"));
    let before = session.summary().elements;
    session
        .apply(&[EditOp::Delete { id: door }])
        .expect("delete");
    assert!(session.row(door).is_none());
    assert_eq!(session.summary().elements, before - 1);
    assert_eq!(
        session.search(&query_types(&["IfcDoor"])).len(),
        summary.doors - 1
    );
}

#[test]
fn undo_after_delete_restores_element() {
    let (mut session, _) = default_session();
    let door = first_id(&session, &query_name("D-L2"));
    session
        .apply(&[EditOp::Delete { id: door }])
        .expect("delete");
    session.undo().expect("undo delete");
    assert!(session.row(door).is_some());
    assert_eq!(session.search(&query_name("D-L2")).len(), 1);
}

// ---------------------------------------------------------------------------------------------
// Save and re-open
// ---------------------------------------------------------------------------------------------

#[test]
fn save_then_reopen_keeps_edits() {
    let (mut session, _) = default_session();
    let wall = first_id(&session, &query_name("W-L3-E"));
    session
        .apply(&[EditOp::SetName {
            id: wall,
            value: Some("Saved wall".into()),
        }])
        .expect("apply");
    let out = std::env::temp_dir().join(format!("plumb_core_save_{}.ifc", std::process::id()));
    session.save(&out).expect("save");
    assert!(session.path().is_none(), "save does not change path()");

    let mut reopened = Session::open(&out).expect("reopen");
    assert_eq!(reopened.path(), Some(out.as_path()));
    assert_eq!(
        reopened.row(wall).unwrap().name.as_deref(),
        Some("Saved wall")
    );
    assert_eq!(reopened.summary().elements, session.summary().elements);
    std::fs::remove_file(&out).ok();
}

#[test]
fn save_to_missing_directory_is_io_error() {
    let (session, _) = default_session();
    let out = std::env::temp_dir()
        .join("plumb_core_no_such_dir_xyz")
        .join("model.ifc");
    assert!(matches!(session.save(&out), Err(CoreError::Io(_))));
}

#[test]
fn save_round_trip_is_exact() {
    let (session, _) = default_session();
    let out = std::env::temp_dir().join(format!("plumb_core_exact_{}.ifc", std::process::id()));
    session.save(&out).expect("save");
    let bytes = std::fs::read(&out).expect("read back");
    let parsed = StepFile::parse(&bytes).expect("parse");
    assert_eq!(&parsed, session.file());
    std::fs::remove_file(&out).ok();
}
