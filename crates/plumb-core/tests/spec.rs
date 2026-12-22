//! Independent acceptance suite for plumb-core: the Session and the four MCP tools.
//!
//! Contract: docs/ARCHITECTURE.md, "plumb-core: the Session (v0.2)", plus the APIs it builds on
//! (plumb-gen, plumb-edit, plumb-clash, plumb-render, plumb-mcp).
//!
//! Model used throughout (plumb-gen rules): bays_x 3, bays_y 2, bay_size 6 m, storey height
//! 3.5 m, 2 ducts per storey, clash_ducts on. Then:
//! - duct "Duct L{k}-1" (d = 0, even) runs at y in [2.8, 3.2], x in [0.5, 17.5], z in
//!   [k*3.5 + 2.85, k*3.5 + 3.15], inside the beam depth: it hits the y-direction beams on the
//!   inner grid lines x = 6 and x = 12 (2 hard clashes per storey, expected_duct_beam_clashes = 4).
//! - duct "Duct L{k}-2" (d = 1, odd) runs at y in [8.8, 9.2], z in [k*3.5 + 2.35, k*3.5 + 2.65],
//!   0.10 m below the beam bottoms: it only comes within 0.2 m of the beams on x = 6 and x = 12.
//! - the model extent is x, y in [-0.4, X + 0.4] / [-0.4, Y + 0.4] (X = 18, Y = 12), z in
//!   [-0.25, S*3.5 - 0.25].

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use base64::Engine as _;
use plumb_core::{
    Aabb, ClashKind, ClashSpec, CoreError, EditOp, ElementRow, Image, PlumbTools, PropValue,
    PropertyValue, Query, RenderSpec, Session,
};
use plumb_gen::{generate, GenOptions, GenSummary};
use plumb_mcp::{Content, ToolHandler, ToolResult};
use plumb_render::HIGHLIGHT;
use plumb_step::StepFile;
use serde_json::{json, Value};

// ---------------------------------------------------------------------------------------------
// helpers
// ---------------------------------------------------------------------------------------------

fn opts(storeys: u32, millimetres: bool) -> GenOptions {
    GenOptions {
        storeys,
        bays_x: 3,
        bays_y: 2,
        bay_size: 6.0,
        storey_height: 3.5,
        ducts_per_storey: 2,
        clash_ducts: true,
        millimetres,
        seed: 1,
    }
}

fn model(o: &GenOptions) -> (Session, GenSummary) {
    let (text, gen) = generate(o);
    let s = Session::from_bytes(text.as_bytes()).expect("generated model opens");
    (s, gen)
}

/// Elements in the plumb sense: columns, beams, slabs, walls, doors and ducts (no openings).
fn element_total(g: &GenSummary) -> usize {
    g.columns + g.beams + g.slabs + g.walls + g.doors + g.ducts
}

/// Model extent in metres (see the module comment): X = 18, Y = 12, top = S * 3.5 - 0.25.
fn model_extent(storeys: u32) -> Aabb {
    Aabb {
        min: [-0.4, -0.4, -0.25],
        max: [18.4, 12.4, storeys as f64 * 3.5 - 0.25],
    }
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

fn assert_close(a: f64, b: f64) {
    assert!(close(a, b), "expected {b}, got {a}");
}

fn assert_vec_close(a: [f64; 3], b: [f64; 3]) {
    for i in 0..3 {
        assert!(close(a[i], b[i]), "expected {b:?}, got {a:?}");
    }
}

fn assert_aabb_close(a: Aabb, b: Aabb) {
    assert_vec_close(a.min, b.min);
    assert_vec_close(a.max, b.max);
}

fn shifted(a: Aabb, d: [f64; 3]) -> Aabb {
    Aabb {
        min: [a.min[0] + d[0], a.min[1] + d[1], a.min[2] + d[2]],
        max: [a.max[0] + d[0], a.max[1] + d[1], a.max[2] + d[2]],
    }
}

/// The element with exactly this name (names are unique in the generated models).
fn row_named(s: &Session, name: &str) -> ElementRow {
    let rows: Vec<ElementRow> = s
        .search(&Query {
            name: Some(name.to_string()),
            ..Default::default()
        })
        .into_iter()
        .filter(|r| r.name.as_deref() == Some(name))
        .collect();
    assert_eq!(rows.len(), 1, "expected exactly one element named {name:?}");
    rows.into_iter().next().unwrap()
}

fn types(names: &[&str]) -> Query {
    Query {
        types: names.iter().map(|t| t.to_string()).collect(),
        ..Default::default()
    }
}

fn duct_beam_spec() -> ClashSpec {
    ClashSpec {
        a: types(&["IfcDuctSegment"]),
        b: Some(types(&["IfcBeam"])),
        ..Default::default()
    }
}

fn temp_file(tag: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, Ordering::SeqCst);
    std::env::temp_dir().join(format!(
        "plumb_core_spec_{}_{}_{}.ifc",
        std::process::id(),
        tag,
        n
    ))
}

fn err_of(r: Result<Session, CoreError>) -> CoreError {
    match r {
        Ok(_) => panic!("expected an error, got a session"),
        Err(e) => e,
    }
}

/// True for pixels that are a shade of HIGHLIGHT: the flat shading factor f in [0.35, 1]
/// (dimmed edges go lower) scales every channel of HIGHLIGHT, so pixel = HIGHLIGHT * f.
fn is_highlight_shade(p: [u8; 3]) -> bool {
    let h = HIGHLIGHT;
    let f = p[0] as f64 / h[0] as f64;
    (0.1..=1.0).contains(&f) && (0..3).all(|i| (p[i] as f64 - h[i] as f64 * f).abs() <= 1.0)
}

fn highlight_pixels(img: &Image) -> usize {
    img.pixels
        .chunks(3)
        .filter(|p| is_highlight_shade([p[0], p[1], p[2]]))
        .count()
}

/// Width and height from the IHDR chunk of a PNG.
fn png_size(png: &[u8]) -> (u32, u32) {
    assert_eq!(&png[..8], &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
    let w = u32::from_be_bytes(png[16..20].try_into().unwrap());
    let h = u32::from_be_bytes(png[20..24].try_into().unwrap());
    (w, h)
}

fn tool_json(r: &ToolResult) -> Value {
    assert!(!r.is_error, "expected success, got {:?}", r.content);
    match &r.content[0] {
        Content::Text(t) => serde_json::from_str(t).expect("tool text is JSON"),
        other => panic!("expected a text item first, got {other:?}"),
    }
}

fn png_from_item(item: &Content) -> Vec<u8> {
    match item {
        Content::Image {
            data_base64,
            mime_type,
        } => {
            assert_eq!(mime_type.as_str(), "image/png");
            base64::engine::general_purpose::STANDARD
                .decode(data_base64)
                .expect("valid base64")
        }
        other => panic!("expected an image item, got {other:?}"),
    }
}

fn text_of(item: &Content) -> String {
    match item {
        Content::Text(t) => t.clone(),
        other => panic!("expected a text item, got {other:?}"),
    }
}

fn assert_tool_error(r: &ToolResult) {
    assert!(r.is_error, "expected a tool error");
    assert_eq!(r.content.len(), 1, "an error result has one text item");
}

// ---------------------------------------------------------------------------------------------
// open, from_bytes, from_file
// ---------------------------------------------------------------------------------------------

#[test]
fn from_bytes_opens_generated_model() {
    // gen.entities counts every DATA instance written; elements are the gen totals.
    let (s, gen) = model(&opts(2, true));
    assert_eq!(s.path(), None);
    assert_eq!(s.file().len(), gen.entities);
    assert_eq!(s.file().schema().as_deref(), Some("IFC4"));
    assert_eq!(s.index().elements().len(), element_total(&gen));
}

#[test]
fn open_reads_file_and_remembers_path() {
    // A file written from plumb-gen text opens with the same entity count and keeps its path.
    let (text, gen) = generate(&opts(1, true));
    let p = temp_file("open");
    std::fs::write(&p, text.as_bytes()).unwrap();
    let mut s = Session::open(&p).expect("open the written file");
    assert_eq!(s.path(), Some(p.as_path()));
    assert_eq!(s.file().len(), gen.entities);
    assert_eq!(s.summary().path.as_deref(), Some(p.to_str().unwrap()));
    std::fs::remove_file(&p).ok();
}

#[test]
fn open_missing_file_is_error() {
    let p = temp_file("missing");
    assert!(Session::open(&p).is_err());
}

#[test]
fn from_bytes_rejects_malformed_step() {
    // Unterminated string literal on the instance line: a STEP parse error.
    let bytes =
        b"ISO-10303-21;\nHEADER;\nENDSEC;\nDATA;\n#1=IFCWALL('abc);\nENDSEC;\nEND-ISO-10303-21;\n";
    assert!(matches!(
        err_of(Session::from_bytes(bytes)),
        CoreError::Step(_)
    ));
}

#[test]
fn from_file_wraps_parsed_file_without_path() {
    let (text, _) = generate(&opts(1, true));
    let parsed = StepFile::parse(text.as_bytes()).unwrap();
    let s = Session::from_file(parsed.clone());
    assert_eq!(s.path(), None);
    assert_eq!(s.file(), &parsed);
}

// ---------------------------------------------------------------------------------------------
// resolve
// ---------------------------------------------------------------------------------------------

#[test]
fn resolve_accepts_hash_and_bare_ids() {
    let (s, _) = model(&opts(1, true));
    let id = row_named(&s, "Duct L1-1").id;
    assert_eq!(s.resolve(&format!("#{id}")), Some(id));
    assert_eq!(s.resolve(&id.to_string()), Some(id));
    assert_eq!(s.resolve(&format!("  #{id}  ")), Some(id));
}

#[test]
fn resolve_accepts_global_id() {
    let (s, _) = model(&opts(1, true));
    let row = row_named(&s, "W-L1-S");
    assert_eq!(row.global_id.len(), 22);
    assert_eq!(s.resolve(&row.global_id), Some(row.id));
}

#[test]
fn resolve_accepts_spatial_entities_by_id_and_guid() {
    // Storeys are not elements but index().element() covers spatial entries too.
    let (s, _) = model(&opts(1, true));
    let storey = row_named(&s, "Level 1");
    assert_eq!(storey.ifc_type, "IfcBuildingStorey");
    assert_eq!(s.resolve(&format!("#{}", storey.id)), Some(storey.id));
    assert_eq!(s.resolve(&storey.global_id), Some(storey.id));
}

#[test]
fn resolve_rejects_junk_and_unknown_references() {
    let (s, _) = model(&opts(1, true));
    for junk in [
        "",
        "#",
        "abc",
        "#abc",
        "-1",
        "1.5",
        "#99999999",
        "0000000000000000000000",
    ] {
        assert_eq!(
            s.resolve(junk),
            None,
            "reference {junk:?} should not resolve"
        );
    }
}

// ---------------------------------------------------------------------------------------------
// row and search
// ---------------------------------------------------------------------------------------------

#[test]
fn row_describes_element_and_storey() {
    let (s, _) = model(&opts(2, true));
    let duct = row_named(&s, "Duct L2-1");
    assert_eq!(duct.ifc_type, "IfcDuctSegment");
    assert_eq!(duct.storey.as_deref(), Some("Level 2"));
    assert_eq!(s.row(duct.id), Some(duct.clone()));
    let storey = s.index().storeys()[0].id;
    assert_eq!(s.row(storey).unwrap().ifc_type, "IfcBuildingStorey");
}

#[test]
fn row_is_none_for_unknown_and_opening_entities() {
    // Openings are neither elements nor spatial entries, so they have no row.
    let (s, _) = model(&opts(1, true));
    assert_eq!(s.row(99_999_999), None);
    let opening = s.file().of_type("IFCOPENINGELEMENT")[0].id;
    assert_eq!(s.row(opening), None);
}

#[test]
fn search_by_type_matches_generator_counts() {
    // Counts come from GenSummary (2 storeys): each type name matches its instances.
    let (s, gen) = model(&opts(2, true));
    let cases = [
        ("IfcWall", gen.walls),
        ("IfcSlab", gen.slabs),
        ("IfcColumn", gen.columns),
        ("IfcBeam", gen.beams),
        ("IfcDoor", gen.doors),
        ("IfcDuctSegment", gen.ducts),
    ];
    for (t, n) in cases {
        assert_eq!(s.search(&types(&[t])).len(), n, "count of {t}");
    }
}

#[test]
fn search_type_groups_follow_subtype_table() {
    // IfcElement holds every element; IfcBuildingElement excludes the duct (a flow segment);
    // IfcFlowSegment holds exactly the ducts.
    let (s, gen) = model(&opts(2, true));
    assert_eq!(s.search(&types(&["IfcElement"])).len(), element_total(&gen));
    assert_eq!(
        s.search(&types(&["IfcBuildingElement"])).len(),
        element_total(&gen) - gen.ducts
    );
    assert_eq!(s.search(&types(&["IfcFlowSegment"])).len(), gen.ducts);
    assert_eq!(
        s.search(&types(&["IfcSpatialStructureElement"])).len(),
        gen.storeys + 2
    );
}

#[test]
fn search_empty_query_returns_elements_and_spatial_sorted_by_id() {
    // Candidates are elements() and spatial(): storeys + site + building are spatial.
    let (s, gen) = model(&opts(2, true));
    let rows = s.search(&Query::default());
    assert_eq!(rows.len(), element_total(&gen) + gen.storeys + 2);
    assert!(rows.windows(2).all(|w| w[0].id < w[1].id));
}

#[test]
fn search_name_is_case_insensitive_substring() {
    // Columns on level 1 are named C-L1-{i}-{j} for i in 0..=3, j in 0..=2: 12 of them.
    let (s, _) = model(&opts(2, true));
    let rows = s.search(&Query {
        name: Some("c-l1-".into()),
        ..Default::default()
    });
    assert_eq!(rows.len(), 4 * 3);
    assert!(rows.iter().all(|r| r.ifc_type == "IfcColumn"));
}

#[test]
fn search_storey_filter_is_case_insensitive() {
    // Level 2 holds 37 elements (slab 1, columns 12, beams 17, walls 4, door 1, ducts 2); the
    // storey entity itself also matches because its storey is itself.
    let (s, _) = model(&opts(2, true));
    let rows = s.search(&Query {
        storey: Some("level 2".into()),
        ..Default::default()
    });
    assert_eq!(rows.len(), 37 + 1);
    assert!(rows.iter().all(|r| r.storey.as_deref() == Some("Level 2")));
}

#[test]
fn search_by_global_id_is_exact() {
    let (s, _) = model(&opts(1, true));
    let target = row_named(&s, "B-L1-1");
    let rows = s.search(&Query {
        global_ids: vec![target.global_id.clone()],
        ..Default::default()
    });
    assert_eq!(rows, vec![target]);
}

#[test]
fn search_limit_truncates_results() {
    let (s, _) = model(&opts(1, true));
    let q = |limit| Query {
        types: vec!["IfcBeam".into()],
        limit: Some(limit),
        ..Default::default()
    };
    assert_eq!(s.search(&q(3)).len(), 3);
    assert_eq!(s.search(&q(0)).len(), 0);
}

#[test]
fn search_property_filter_matches_text_values() {
    // Reference IFCIDENTIFIER('DUCT-L2-1') is the only text match.
    let (s, _) = model(&opts(2, true));
    let rows = s.search(&Query {
        property: Some(plumb_core::PropertyFilter {
            pset: Some("Pset_DuctSegmentCommon".into()),
            name: "Reference".into(),
            value: Some("DUCT-L2-1".into()),
        }),
        ..Default::default()
    });
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].name.as_deref(), Some("Duct L2-1"));
}

#[test]
fn search_property_filter_matches_booleans_and_respects_pset() {
    // IsExternal is TRUE on all 4 walls per storey; FALSE matches nothing; a property name
    // that only exists in another pset does not match when pset is given.
    let (s, gen) = model(&opts(2, true));
    let prop = |pset: Option<&str>, name: &str, value: Option<&str>| Query {
        property: Some(plumb_core::PropertyFilter {
            pset: pset.map(|p| p.to_string()),
            name: name.to_string(),
            value: value.map(|v| v.to_string()),
        }),
        ..Default::default()
    };
    assert_eq!(
        s.search(&prop(Some("Pset_WallCommon"), "IsExternal", Some("true")))
            .len(),
        gen.walls
    );
    assert_eq!(s.search(&prop(None, "IsExternal", Some("false"))).len(), 0);
    assert_eq!(
        s.search(&prop(Some("Pset_ColumnCommon"), "IsExternal", None))
            .len(),
        0
    );
    assert_eq!(
        s.search(&prop(None, "LoadBearing", None)).len(),
        gen.columns
    );
}

// ---------------------------------------------------------------------------------------------
// details, mesh and bounds
// ---------------------------------------------------------------------------------------------

#[test]
fn details_lists_property_sets_and_container() {
    let (mut s, _) = model(&opts(1, true));
    let wall = row_named(&s, "W-L1-S").id;
    let storey = s.index().storeys()[0].id;
    let d = s.details(wall).expect("wall details");
    assert_eq!(d.container, Some(storey));
    let ps = d
        .property_sets
        .iter()
        .find(|p| p.name == "Pset_WallCommon")
        .expect("wall has Pset_WallCommon");
    assert!(!ps.from_type);
    assert!(ps
        .properties
        .contains(&("IsExternal".to_string(), PropValue::Bool(true))));
    assert!(ps
        .properties
        .contains(&("FireRating".to_string(), PropValue::Text("60".into()))));
}

#[test]
fn details_reports_column_and_duct_properties() {
    let (mut s, _) = model(&opts(1, true));
    let col = row_named(&s, "C-L1-0-0").id;
    let duct = row_named(&s, "Duct L1-1").id;
    let c = s.details(col).unwrap();
    let cps = c
        .property_sets
        .iter()
        .find(|p| p.name == "Pset_ColumnCommon")
        .unwrap();
    assert!(cps
        .properties
        .contains(&("LoadBearing".to_string(), PropValue::Bool(true))));
    let d = s.details(duct).unwrap();
    let dps = d
        .property_sets
        .iter()
        .find(|p| p.name == "Pset_DuctSegmentCommon")
        .unwrap();
    assert!(dps
        .properties
        .contains(&("Reference".to_string(), PropValue::Text("DUCT-L1-1".into()))));
}

#[test]
fn details_bounds_match_known_geometry_in_metres() {
    // Duct L1-1: x [0.5, 17.5], y [2.8, 3.2], z [2.85, 3.15] (see module comment).
    // Column C-L1-0-0: x, y [-0.2, 0.2], z [0, 2.75]. Slab L1: x [-0.4, 18.4], y [-0.4, 12.4], z [-0.25, 0].
    let (mut s, _) = model(&opts(1, true));
    let duct = row_named(&s, "Duct L1-1").id;
    let col = row_named(&s, "C-L1-0-0").id;
    let slab = row_named(&s, "Slab L1").id;
    assert_aabb_close(
        s.details(duct).unwrap().bounds.unwrap(),
        Aabb {
            min: [0.5, 2.8, 2.85],
            max: [17.5, 3.2, 3.15],
        },
    );
    assert_aabb_close(
        s.details(col).unwrap().bounds.unwrap(),
        Aabb {
            min: [-0.2, -0.2, 0.0],
            max: [0.2, 0.2, 2.75],
        },
    );
    assert_aabb_close(
        s.details(slab).unwrap().bounds.unwrap(),
        Aabb {
            min: [-0.4, -0.4, -0.25],
            max: [18.4, 12.4, 0.0],
        },
    );
}

#[test]
fn details_is_none_for_unknown_and_opening_entities() {
    let (mut s, _) = model(&opts(1, true));
    assert!(s.details(99_999_999).is_none());
    let opening = s.file().of_type("IFCOPENINGELEMENT")[0].id;
    assert!(s.details(opening).is_none());
}

#[test]
fn mesh_is_present_for_elements_and_absent_for_unknown() {
    let (mut s, _) = model(&opts(1, true));
    let id = row_named(&s, "Duct L1-2").id;
    let aabb = s.mesh(id).expect("duct has a mesh").aabb();
    assert!(!s.mesh(id).unwrap().is_empty());
    assert_aabb_close(
        aabb,
        Aabb {
            min: [0.5, 8.8, 2.35],
            max: [17.5, 9.2, 2.65],
        },
    );
    assert!(s.mesh(99_999_999).is_none());
}

#[test]
fn bounds_equal_model_extent_in_metres_and_millimetres() {
    // Walls and slabs set the extent; the lowest slab bottom is -0.25 m, the highest top S*3.5 - 0.25.
    let (mut mm, gen_mm) = model(&opts(2, true));
    let (mut m, gen_m) = model(&opts(2, false));
    assert_eq!(gen_mm, gen_m);
    assert_aabb_close(mm.bounds().unwrap(), model_extent(2));
    assert_aabb_close(m.bounds().unwrap(), model_extent(2));
}

#[test]
fn bounds_is_none_for_model_without_elements() {
    // A file with only a project and no building elements has no element meshes.
    let text = "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION(('x'),'2;1');\nFILE_NAME('','',(''),(''),'','','');\nFILE_SCHEMA(('IFC4'));\nENDSEC;\nDATA;\n#1=IFCPROJECT('0YvctVUKr0kugbFTf53O9L',$,'P',$,$,$,$,$,$);\nENDSEC;\nEND-ISO-10303-21;\n";
    let mut s = Session::from_bytes(text.as_bytes()).expect("minimal file opens");
    assert_eq!(s.bounds(), None);
    assert_eq!(s.summary().bounds, None);
}

#[test]
fn move_shifts_mesh_bounds_by_delta_in_metres() {
    // Metre model: model units equal metres. Duct L1-2 before: min [0.5, 8.8, 2.35], max [17.5, 9.2, 2.65].
    let (mut s, _) = model(&opts(1, false));
    let id = row_named(&s, "Duct L1-2").id;
    let before = s.details(id).unwrap().bounds.unwrap(); // fills the mesh cache
    let delta = [1.0, 0.5, -0.25];
    s.apply(&[EditOp::Move { id, delta }])
        .expect("move applies");
    let after = s.details(id).unwrap().bounds.unwrap();
    assert_aabb_close(after, shifted(before, delta));
    assert_aabb_close(
        after,
        Aabb {
            min: [1.5, 9.3, 2.1],
            max: [18.5, 9.7, 2.4],
        },
    );
    assert_aabb_close(s.mesh(id).unwrap().aabb(), after);
}

#[test]
fn move_delta_is_in_model_units_for_millimetre_models() {
    // Millimetre model: delta [1000, 0, 0] is one metre in the mesh.
    let (mut s, _) = model(&opts(1, true));
    let id = row_named(&s, "Duct L1-2").id;
    let before = s.details(id).unwrap().bounds.unwrap();
    s.apply(&[EditOp::Move {
        id,
        delta: [1000.0, 0.0, 0.0],
    }])
    .unwrap();
    let after = s.details(id).unwrap().bounds.unwrap();
    assert_aabb_close(after, shifted(before, [1.0, 0.0, 0.0]));
}

#[test]
fn undo_and_redo_restore_mesh_bounds() {
    let (mut s, _) = model(&opts(1, false));
    let id = row_named(&s, "Duct L1-2").id;
    let original = s.details(id).unwrap().bounds.unwrap();
    s.apply(&[EditOp::Move {
        id,
        delta: [2.0, 0.0, 0.0],
    }])
    .unwrap();
    let moved = s.details(id).unwrap().bounds.unwrap();
    assert_aabb_close(moved, shifted(original, [2.0, 0.0, 0.0]));
    s.undo().expect("undo");
    assert_aabb_close(s.details(id).unwrap().bounds.unwrap(), original);
    s.redo().expect("redo");
    assert_aabb_close(s.details(id).unwrap().bounds.unwrap(), moved);
}

#[test]
fn model_bounds_follow_edits() {
    // Moving Duct L1-1 by +1 m in x pushes its far end to 18.5 m, past the walls at 18.4 m.
    let (mut s, _) = model(&opts(1, false));
    assert_close(s.bounds().unwrap().max[0], 18.4);
    let id = row_named(&s, "Duct L1-1").id;
    s.apply(&[EditOp::Move {
        id,
        delta: [1.0, 0.0, 0.0],
    }])
    .unwrap();
    assert_close(s.bounds().unwrap().max[0], 18.5);
}

// ---------------------------------------------------------------------------------------------
// summary
// ---------------------------------------------------------------------------------------------

#[test]
fn summary_fields_for_two_storey_millimetre_model() {
    let (mut s, gen) = model(&opts(2, true));
    let sum = s.summary();
    assert_eq!(sum.path, None);
    assert_eq!(sum.schema, "IFC4");
    assert_eq!(sum.entities, gen.entities);
    assert_eq!(sum.elements, element_total(&gen));
    assert_eq!(sum.spatial, gen.storeys + 2); // storeys, site and building
    assert_close(sum.length_unit_scale, 0.001);
    assert_eq!((sum.undo_depth, sum.redo_depth), (0, 0));
    assert_aabb_close(sum.bounds.unwrap(), model_extent(2));
}

#[test]
fn summary_metre_model_has_unit_scale_one() {
    let (mut s, _) = model(&opts(1, false));
    assert_close(s.summary().length_unit_scale, 1.0);
}

#[test]
fn summary_storeys_report_elevations_in_metres() {
    // The file has 3500 for millimetres and 3.5 for metres; the summary is in metres (v0.5.0).
    let (mut mm, _) = model(&opts(2, true));
    let sum = mm.summary();
    assert_eq!(sum.storeys.len(), 2);
    assert_eq!(sum.storeys[0].name.as_deref(), Some("Level 1"));
    assert_eq!(sum.storeys[1].name.as_deref(), Some("Level 2"));
    assert_close(sum.storeys[0].elevation.unwrap(), 0.0);
    assert_close(sum.storeys[1].elevation.unwrap(), 3.5);
    let (mut m, _) = model(&opts(2, false));
    assert_close(m.summary().storeys[1].elevation.unwrap(), 3.5);
}

#[test]
fn summary_counts_by_type_match_generator() {
    let (mut s, gen) = model(&opts(2, true));
    let counts = s.summary().counts_by_type;
    let count = |name: &str| {
        counts
            .iter()
            .find(|(t, _)| t == name)
            .map(|(_, n)| *n)
            .unwrap_or(0)
    };
    assert_eq!(count("IfcWall"), gen.walls);
    assert_eq!(count("IfcSlab"), gen.slabs);
    assert_eq!(count("IfcColumn"), gen.columns);
    assert_eq!(count("IfcBeam"), gen.beams);
    assert_eq!(count("IfcDoor"), gen.doors);
    assert_eq!(count("IfcDuctSegment"), gen.ducts);
    assert!(
        counts.windows(2).all(|w| w[0].1 >= w[1].1),
        "sorted by count descending"
    );
}

// ---------------------------------------------------------------------------------------------
// clash
// ---------------------------------------------------------------------------------------------

#[test]
fn clash_ducts_against_beams_totals_expected_hard_clashes() {
    // expected_duct_beam_clashes = 2 storeys x ceil(2 / 2) x (3 - 1) = 4.
    let (mut s, gen) = model(&opts(2, true));
    assert_eq!(gen.expected_duct_beam_clashes, 4);
    let rep = s.clash(&duct_beam_spec());
    assert_eq!(rep.set_a, gen.ducts);
    assert_eq!(rep.set_b, gen.beams);
    assert_eq!(rep.total, gen.expected_duct_beam_clashes);
    assert_eq!(rep.clashes.len(), rep.total);
    for c in &rep.clashes {
        assert_eq!(c.kind, ClashKind::Hard);
        assert_eq!(c.distance, 0.0);
        assert_eq!(c.a.ifc_type, "IfcDuctSegment");
        assert_eq!(c.b.ifc_type, "IfcBeam");
        assert_eq!(c.a.storey, c.b.storey);
    }
}

#[test]
fn clash_only_even_ducts_clash_each_twice() {
    // The even ducts are "Duct L{k}-1"; each hits the beams on x = 6 and x = 12.
    let (mut s, _) = model(&opts(2, true));
    let rep = s.clash(&duct_beam_spec());
    assert!(rep
        .clashes
        .iter()
        .all(|c| c.a.name.as_deref().unwrap().ends_with("-1")));
    let mut per_duct: BTreeMap<u64, usize> = BTreeMap::new();
    for c in &rep.clashes {
        *per_duct.entry(c.a.id).or_default() += 1;
    }
    assert_eq!(per_duct.len(), 2);
    assert!(per_duct.values().all(|&n| n == 2));
}

#[test]
fn clash_hard_points_are_centres_of_the_aabb_intersection() {
    // Duct (y [2.8, 3.2], z [2.85, 3.15] on level 1) and beam on x = 6 (x [5.85, 6.15]):
    // intersection centre (6, 3, 3). Same on x = 12, and +3.5 m up on level 2.
    let (mut s, _) = model(&opts(2, true));
    let rep = s.clash(&duct_beam_spec());
    let mut got: Vec<[f64; 3]> = rep.clashes.iter().map(|c| c.point).collect();
    let mut want = [
        [6.0, 3.0, 3.0],
        [12.0, 3.0, 3.0],
        [6.0, 3.0, 6.5],
        [12.0, 3.0, 6.5],
    ];
    let key = |p: &[f64; 3]| {
        [
            (p[0] * 1e3) as i64,
            (p[1] * 1e3) as i64,
            (p[2] * 1e3) as i64,
        ]
    };
    got.sort_by_key(key);
    want.sort_by_key(key);
    assert_eq!(got.len(), want.len());
    for (g, w) in got.iter().zip(want.iter()) {
        assert_vec_close(*g, *w);
    }
}

#[test]
fn clash_tolerance_filters_by_intersection_extent() {
    // Every duct-beam intersection has extents of at least 0.3 m (x 0.3, y 0.4, z 0.3).
    let (mut s, gen) = model(&opts(2, true));
    let with = |tol: f64| ClashSpec {
        tolerance: tol,
        ..duct_beam_spec()
    };
    assert_eq!(s.clash(&with(0.2)).total, gen.expected_duct_beam_clashes);
    assert_eq!(s.clash(&with(0.45)).total, 0);
}

#[test]
fn clash_limit_truncates_rows_but_not_total() {
    let (mut s, gen) = model(&opts(2, true));
    let one = s.clash(&ClashSpec {
        limit: Some(1),
        ..duct_beam_spec()
    });
    assert_eq!(one.clashes.len(), 1);
    assert_eq!(one.total, gen.expected_duct_beam_clashes);
    let none = s.clash(&ClashSpec {
        limit: Some(0),
        ..duct_beam_spec()
    });
    assert_eq!(none.clashes.len(), 0);
    assert_eq!(none.total, gen.expected_duct_beam_clashes);
}

#[test]
fn clash_single_set_is_ordered_and_unique() {
    // With no set_b every unordered pair of distinct elements is tested once: a < b. Worst first
    // (v0.5.0): by overlap to a micrometre, then by a and b.
    let (mut s, gen) = model(&opts(2, true));
    let rep = s.clash(&ClashSpec::default());
    assert_eq!(rep.set_a, element_total(&gen));
    assert_eq!(rep.set_b, 0);
    assert!(rep.total > 0);
    assert_eq!(rep.total, rep.clashes.len());
    assert!(rep.clashes.iter().all(|c| c.a.id < c.b.id));
    let keys: Vec<(i64, u64, u64)> = rep
        .clashes
        .iter()
        .map(|c| {
            let overlap = c.overlap.expect("every clash is a hard one");
            (-(overlap * 1e6).round() as i64, c.a.id, c.b.id)
        })
        .collect();
    assert!(
        keys.windows(2).all(|w| w[0] < w[1]),
        "sorted and no repeated pair"
    );
}

#[test]
fn clash_single_set_has_no_door_host_wall_pairs() {
    // The door sits in its host wall; fills pairs are ignored, so no door/wall clash is reported.
    let (mut s, _) = model(&opts(2, true));
    let rep = s.clash(&ClashSpec::default());
    for c in &rep.clashes {
        let pair = (c.a.ifc_type.as_str(), c.b.ifc_type.as_str());
        assert!(
            pair != ("IfcDoor", "IfcWall") && pair != ("IfcWall", "IfcDoor"),
            "door and host wall should not clash: {pair:?}"
        );
    }
}

#[test]
fn clash_door_against_walls_is_empty_because_host_pairs_are_ignored() {
    let (mut s, _) = model(&opts(2, true));
    let rep = s.clash(&ClashSpec {
        a: types(&["IfcDoor"]),
        b: Some(types(&["IfcWall"])),
        ..Default::default()
    });
    assert_eq!(rep.set_a, 2);
    assert_eq!(rep.total, 0);
}

#[test]
fn clash_clearance_reports_gap_between_odd_ducts_and_beams() {
    // Odd ducts ("Duct L{k}-2") sit 0.10 m below the beam bottoms, over beams on x = 6 and x = 12:
    // 2 clearance clashes per storey at distance 0.10, point z = k*3.5 + 2.70.
    // Even ducts intersect beams, so they stay hard and are not repeated as clearance.
    let (mut s, gen) = model(&opts(2, true));
    let rep = s.clash(&ClashSpec {
        clearance: Some(0.2),
        ..duct_beam_spec()
    });
    let hard: Vec<_> = rep
        .clashes
        .iter()
        .filter(|c| c.kind == ClashKind::Hard)
        .collect();
    let clear: Vec<_> = rep
        .clashes
        .iter()
        .filter(|c| c.kind == ClashKind::Clearance)
        .collect();
    assert_eq!(hard.len(), gen.expected_duct_beam_clashes);
    assert_eq!(clear.len(), 2 * gen.storeys);
    assert_eq!(rep.total, hard.len() + clear.len());
    for c in clear {
        assert!(c.a.name.as_deref().unwrap().ends_with("-2"));
        assert_close(c.distance, 0.10);
        assert!([2.7, 6.2].iter().any(|z| close(c.point[2], *z)));
    }
}

#[test]
fn clash_clearance_below_gap_reports_nothing() {
    let (mut s, gen) = model(&opts(2, true));
    let rep = s.clash(&ClashSpec {
        clearance: Some(0.05),
        ..duct_beam_spec()
    });
    assert!(rep.clashes.iter().all(|c| c.kind == ClashKind::Hard));
    assert_eq!(rep.total, gen.expected_duct_beam_clashes);
}

#[test]
fn clash_empty_set_gives_empty_report() {
    let (mut s, _) = model(&opts(1, true));
    let rep = s.clash(&ClashSpec {
        a: types(&["IfcRoof"]),
        b: Some(types(&["IfcBeam"])),
        ..Default::default()
    });
    assert_eq!((rep.set_a, rep.total), (0, 0));
    assert!(rep.clashes.is_empty());
}

// ---------------------------------------------------------------------------------------------
// render
// ---------------------------------------------------------------------------------------------

#[test]
fn render_default_size_is_800_by_600() {
    let (mut s, _) = model(&opts(1, true));
    let img = s.render(&RenderSpec::default()).expect("default render");
    assert_eq!((img.width, img.height), (800, 600));
    assert_eq!(img.pixels.len(), 800 * 600 * 3);
}

#[test]
fn render_view_names_are_case_insensitive() {
    let (mut s, _) = model(&opts(1, true));
    for v in ["top", "FRONT", "Right", "iso"] {
        let img = s
            .render(&RenderSpec {
                view: Some(v.into()),
                width: Some(64),
                height: Some(48),
                ..Default::default()
            })
            .unwrap_or_else(|e| panic!("view {v} should render: {e}"));
        assert_eq!((img.width, img.height), (64, 48));
    }
}

#[test]
fn render_accepts_size_limits_and_rejects_outside_them() {
    let (mut s, _) = model(&opts(1, true));
    let size = |w: u32, h: u32| RenderSpec {
        width: Some(w),
        height: Some(h),
        ..Default::default()
    };
    let wide = s.render(&size(4096, 1)).expect("4096 wide is allowed");
    assert_eq!((wide.width, wide.height), (4096, 1));
    for bad in [size(0, 10), size(4097, 10), size(10, 0), size(10, 4097)] {
        assert!(matches!(s.render(&bad), Err(CoreError::Invalid(_))));
    }
}

#[test]
fn render_rejects_bad_view_and_unresolved_references() {
    let (mut s, _) = model(&opts(1, true));
    let bad_view = RenderSpec {
        view: Some("oblique".into()),
        width: Some(32),
        height: Some(32),
        ..Default::default()
    };
    assert!(matches!(s.render(&bad_view), Err(CoreError::Invalid(_))));
    let bad_highlight = RenderSpec {
        highlight: vec!["#99999999".into()],
        width: Some(32),
        height: Some(32),
        ..Default::default()
    };
    assert!(matches!(
        s.render(&bad_highlight),
        Err(CoreError::Invalid(_))
    ));
    let bad_focus = RenderSpec {
        focus: vec!["NOT-A-GUID-AT-ALL-XX".into()],
        width: Some(32),
        height: Some(32),
        ..Default::default()
    };
    assert!(matches!(s.render(&bad_focus), Err(CoreError::Invalid(_))));
}

#[test]
fn render_highlight_draws_highlight_coloured_pixels() {
    // Ordinary element colours (duct orange, walls grey, door brown) never look like HIGHLIGHT.
    let (mut s, _) = model(&opts(1, true));
    let id = row_named(&s, "Duct L1-1").id;
    let small = |h: Vec<String>| RenderSpec {
        highlight: h,
        width: Some(160),
        height: Some(120),
        ..Default::default()
    };
    let plain = s.render(&small(vec![])).unwrap();
    let hl = s.render(&small(vec![format!("#{id}")])).unwrap();
    assert_eq!(highlight_pixels(&plain), 0);
    assert!(highlight_pixels(&hl) > 0);
    assert_ne!(plain, hl);
}

#[test]
fn render_reference_forms_select_the_same_element() {
    // "#id", the bare id and the GlobalId all resolve to the same element: identical images.
    let (mut s, _) = model(&opts(1, true));
    let row = row_named(&s, "Duct L1-1");
    let render = |s: &mut Session, r: String| {
        s.render(&RenderSpec {
            highlight: vec![r],
            width: Some(120),
            height: Some(90),
            ..Default::default()
        })
        .unwrap()
    };
    let a = render(&mut s, format!("#{}", row.id));
    let b = render(&mut s, row.id.to_string());
    let c = render(&mut s, row.global_id.clone());
    assert_eq!(a, b);
    assert_eq!(a, c);
}

#[test]
fn render_dim_others_defaults_follow_highlight() {
    // dim_others: None means !highlight.is_empty().
    let (mut s, _) = model(&opts(1, true));
    let id = row_named(&s, "Duct L1-1").id;
    let base = RenderSpec {
        width: Some(160),
        height: Some(120),
        ..Default::default()
    };
    let hl = RenderSpec {
        highlight: vec![format!("#{id}")],
        ..base.clone()
    };
    let implicit = s.render(&hl).unwrap();
    let explicit_on = s
        .render(&RenderSpec {
            dim_others: Some(true),
            ..hl.clone()
        })
        .unwrap();
    let explicit_off = s
        .render(&RenderSpec {
            dim_others: Some(false),
            ..hl.clone()
        })
        .unwrap();
    assert_eq!(implicit, explicit_on);
    assert_ne!(implicit, explicit_off);
    let none_hl = s.render(&base).unwrap();
    let none_off = s
        .render(&RenderSpec {
            dim_others: Some(false),
            ..base.clone()
        })
        .unwrap();
    assert_eq!(none_hl, none_off);
}

#[test]
fn render_is_deterministic() {
    let (mut s, _) = model(&opts(2, true));
    let spec = RenderSpec {
        view: Some("front".into()),
        width: Some(200),
        height: Some(150),
        ..Default::default()
    };
    assert_eq!(s.render(&spec).unwrap(), s.render(&spec).unwrap());
}

#[test]
fn render_focus_changes_view_and_keeps_highlight_visible() {
    let (mut s, _) = model(&opts(1, true));
    let id = row_named(&s, "Duct L1-1").id;
    let whole = RenderSpec {
        highlight: vec![format!("#{id}")],
        width: Some(160),
        height: Some(120),
        ..Default::default()
    };
    let focused = RenderSpec {
        focus: vec![format!("#{id}")],
        ..whole.clone()
    };
    let w = s.render(&whole).unwrap();
    let f = s.render(&focused).unwrap();
    assert_ne!(w, f);
    assert!(highlight_pixels(&f) > 0);
}

// ---------------------------------------------------------------------------------------------
// apply, undo, redo, save
// ---------------------------------------------------------------------------------------------

#[test]
fn apply_set_name_updates_row_and_reports_changeset() {
    let (mut s, _) = model(&opts(1, true));
    let id = row_named(&s, "Duct L1-1").id;
    let cs = s
        .apply(&[EditOp::SetName {
            id,
            value: Some("Main supply".into()),
        }])
        .expect("set_name applies");
    // Only the element's own entity changes.
    assert_eq!(cs.modified, vec![id]);
    assert!(cs.added.is_empty());
    assert!(cs.removed.is_empty());
    assert_eq!(s.row(id).unwrap().name.as_deref(), Some("Main supply"));
    assert_eq!(s.undo_depth(), 1);
    assert_eq!(s.redo_depth(), 0);
}

#[test]
fn apply_empty_ops_records_nothing() {
    let (mut s, _) = model(&opts(1, true));
    let before = s.file().clone();
    let cs = s.apply(&[]).unwrap();
    assert!(cs.added.is_empty() && cs.modified.is_empty() && cs.removed.is_empty());
    assert_eq!(s.undo_depth(), 0);
    assert_eq!(s.file(), &before);
}

#[test]
fn apply_errors_are_edit_errors_and_leave_the_model_unchanged() {
    let (mut s, _) = model(&opts(1, true));
    let id = row_named(&s, "Duct L1-1").id;
    let point = s.file().of_type("IFCCARTESIANPOINT")[0].id;
    let missing = s.apply(&[EditOp::SetName {
        id: 99_999_999,
        value: None,
    }]);
    assert!(matches!(missing, Err(CoreError::Edit(_))));
    let unrooted = s.apply(&[EditOp::SetName {
        id: point,
        value: None,
    }]);
    assert!(matches!(unrooted, Err(CoreError::Edit(_))));
    assert_eq!(s.undo_depth(), 0);
    assert_eq!(s.row(id).unwrap().name.as_deref(), Some("Duct L1-1"));
}

#[test]
fn apply_is_atomic_when_a_later_op_fails() {
    let (mut s, _) = model(&opts(1, true));
    let id = row_named(&s, "Duct L1-1").id;
    let before = s.file().clone();
    let r = s.apply(&[
        EditOp::SetName {
            id,
            value: Some("Changed".into()),
        },
        EditOp::SetName {
            id: 99_999_999,
            value: None,
        },
    ]);
    assert!(matches!(r, Err(CoreError::Edit(_))));
    assert_eq!(s.file(), &before);
    assert_eq!(s.undo_depth(), 0);
}

#[test]
fn undo_and_redo_round_trip_restores_the_file_exactly() {
    let (mut s, _) = model(&opts(1, true));
    let id = row_named(&s, "Duct L1-1").id;
    let original = s.file().clone();
    s.apply(&[EditOp::SetName {
        id,
        value: Some("Edited".into()),
    }])
    .unwrap();
    let edited = s.file().clone();
    assert_ne!(edited, original);

    let u = s.undo().expect("one edit to undo");
    assert_eq!(s.file(), &original);
    assert_eq!(u.modified, vec![id]);
    assert_eq!((s.undo_depth(), s.redo_depth()), (0, 1));
    assert!(s.undo().is_none(), "nothing left to undo");

    let r = s.redo().expect("one edit to redo");
    assert_eq!(s.file(), &edited);
    assert_eq!(r.modified, vec![id]);
    assert!(s.redo().is_none(), "nothing left to redo");
}

#[test]
fn undo_depth_counts_transactions() {
    let (mut s, _) = model(&opts(1, true));
    let id = row_named(&s, "Duct L1-1").id;
    s.apply(&[EditOp::SetName {
        id,
        value: Some("A".into()),
    }])
    .unwrap();
    s.apply(&[EditOp::SetName {
        id,
        value: Some("B".into()),
    }])
    .unwrap();
    assert_eq!((s.undo_depth(), s.redo_depth()), (2, 0));
    s.undo().unwrap();
    assert_eq!((s.undo_depth(), s.redo_depth()), (1, 1));
    assert_eq!(s.row(id).unwrap().name.as_deref(), Some("A"));
}

#[test]
fn new_apply_clears_redo_stack() {
    let (mut s, _) = model(&opts(1, true));
    let id = row_named(&s, "Duct L1-1").id;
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
    assert_eq!(s.row(id).unwrap().name.as_deref(), Some("B"));
}

#[test]
fn apply_set_property_is_visible_in_details() {
    let (mut s, _) = model(&opts(1, true));
    let wall = row_named(&s, "W-L1-S").id;
    s.apply(&[EditOp::SetProperty {
        id: wall,
        pset: "Pset_WallCommon".into(),
        name: "FireRating".into(),
        value: PropertyValue::Text("90".into()),
    }])
    .unwrap();
    let d = s.details(wall).unwrap();
    let ps = d
        .property_sets
        .iter()
        .find(|p| p.name == "Pset_WallCommon")
        .unwrap();
    assert!(ps
        .properties
        .contains(&("FireRating".to_string(), PropValue::Text("90".into()))));
    assert!(ps
        .properties
        .contains(&("IsExternal".to_string(), PropValue::Bool(true))));
}

#[test]
fn apply_delete_removes_element_from_index_and_search() {
    let (mut s, gen) = model(&opts(1, true));
    let duct = row_named(&s, "Duct L1-1").id;
    s.apply(&[EditOp::Delete { id: duct }]).unwrap();
    assert!(s.row(duct).is_none());
    assert!(s.resolve(&format!("#{duct}")).is_none());
    assert!(s.details(duct).is_none());
    assert_eq!(s.search(&types(&["IfcDuctSegment"])).len(), gen.ducts - 1);
}

#[test]
fn save_round_trip_reopens_with_the_edit_applied() {
    let (mut s, _) = model(&opts(1, true));
    let id = row_named(&s, "Duct L1-1").id;
    s.apply(&[EditOp::SetName {
        id,
        value: Some("Saved name".into()),
    }])
    .unwrap();
    let p = temp_file("save");
    s.save(&p).expect("save writes the file");
    assert_eq!(s.path(), None, "save does not change path()");
    let mut reopened = Session::open(&p).expect("saved file opens");
    assert_eq!(reopened.path(), Some(p.as_path()));
    assert_eq!(
        reopened.row(id).unwrap().name.as_deref(),
        Some("Saved name")
    );
    assert_eq!(reopened.file(), s.file());
    assert_eq!(reopened.summary().elements, s.index().elements().len());
    std::fs::remove_file(&p).ok();
}

#[test]
fn save_writes_current_state_not_undone_state() {
    let (mut s, _) = model(&opts(1, true));
    let id = row_named(&s, "Duct L1-1").id;
    s.apply(&[EditOp::SetName {
        id,
        value: Some("Kept".into()),
    }])
    .unwrap();
    s.undo().unwrap();
    let p = temp_file("save_after_undo");
    s.save(&p).unwrap();
    let reopened = Session::open(&p).unwrap();
    assert_eq!(reopened.row(id).unwrap().name.as_deref(), Some("Duct L1-1"));
    std::fs::remove_file(&p).ok();
}

#[test]
fn save_to_missing_directory_is_error() {
    let (s, _) = model(&opts(1, true));
    let p = std::env::temp_dir()
        .join("plumb_core_spec_no_such_dir")
        .join("out.ifc");
    assert!(s.save(&p).is_err());
}

// ---------------------------------------------------------------------------------------------
// MCP tools
// ---------------------------------------------------------------------------------------------

#[test]
fn mcp_server_identity_and_tool_list() {
    let (s, _) = model(&opts(1, true));
    let t = PlumbTools::new(s);
    assert_eq!(t.server_name(), "plumb");
    assert_eq!(t.server_version(), env!("CARGO_PKG_VERSION"));
    assert!(t.instructions().is_some_and(|i| !i.trim().is_empty()));
    let defs = t.tools();
    let mut names: Vec<&str> = defs.iter().map(|d| d.name.as_str()).collect();
    names.sort();
    assert_eq!(names, vec!["clash", "edit", "query", "render"]);
    assert!(defs.iter().all(|d| d.input_schema["type"] == "object"));
}

#[test]
fn mcp_query_without_arguments_returns_model_summary() {
    let (s, gen) = model(&opts(2, true));
    let mut t = PlumbTools::new(s);
    let r = t.call("query", json!({}));
    assert_eq!(r.content.len(), 1);
    let j = tool_json(&r);
    assert_eq!(j["schema"], "IFC4");
    assert_eq!(j["entities"], json!(gen.entities));
    assert_eq!(j["elements"], json!(element_total(&gen)));
    assert_eq!(j["spatial"], json!(gen.storeys + 2));
}

#[test]
fn mcp_query_element_accepts_hash_bare_and_guid_references() {
    let (s, _) = model(&opts(1, true));
    let row = row_named(&s, "Duct L1-2");
    let mut t = PlumbTools::new(s);
    for reference in [
        format!("#{}", row.id),
        row.id.to_string(),
        row.global_id.clone(),
    ] {
        let j = tool_json(&t.call("query", json!({ "element": reference })));
        assert_eq!(j["id"], json!(row.id));
        assert_eq!(j["ifc_type"], "IfcDuctSegment");
        assert_eq!(j["storey"], "Level 1");
        let min = j["bounds"]["min"].as_array().unwrap();
        for (got, want) in min.iter().zip([0.5, 8.8, 2.35]) {
            assert_close(got.as_f64().unwrap(), want);
        }
        assert!(j["property_sets"]
            .to_string()
            .contains("Pset_DuctSegmentCommon"));
    }
}

#[test]
fn mcp_query_element_errors() {
    let (s, _) = model(&opts(1, true));
    let row = row_named(&s, "Duct L1-1");
    let mut t = PlumbTools::new(s);
    assert_tool_error(&t.call("query", json!({ "element": "#99999999" })));
    assert_tool_error(&t.call("query", json!({ "element": "nonsense" })));
    assert_tool_error(&t.call("query", json!({ "element": 5 })));
    assert_tool_error(&t.call(
        "query",
        json!({ "element": format!("#{}", row.id), "filter": {} }),
    ));
}

#[test]
fn mcp_query_filter_reports_count_truncated_and_elements() {
    let (s, gen) = model(&opts(2, true));
    let mut t = PlumbTools::new(s);
    let j = tool_json(&t.call(
        "query",
        json!({ "filter": { "types": ["IfcBeam"], "limit": 5 } }),
    ));
    assert_eq!(j["count"], json!(gen.beams));
    assert_eq!(j["truncated"], true);
    assert_eq!(j["elements"].as_array().unwrap().len(), 5);

    let all = tool_json(&t.call("query", json!({ "filter": { "types": ["IfcBeam"] } })));
    assert_eq!(all["count"], json!(gen.beams));
    assert_eq!(all["truncated"], false);
    assert_eq!(all["elements"].as_array().unwrap().len(), gen.beams);
}

#[test]
fn mcp_query_filter_default_limit_is_100() {
    // 3 storeys: 111 elements + 5 spatial entries = 116 matches; only 100 rows come back.
    let (s, gen) = model(&opts(3, true));
    let mut t = PlumbTools::new(s);
    let j = tool_json(&t.call("query", json!({ "filter": {} })));
    assert_eq!(j["count"], json!(element_total(&gen) + gen.storeys + 2));
    assert_eq!(j["truncated"], true);
    assert_eq!(j["elements"].as_array().unwrap().len(), 100);
}

#[test]
fn mcp_query_filter_properties_flag_adds_property_sets() {
    let (s, _) = model(&opts(1, true));
    let mut t = PlumbTools::new(s);
    let with = tool_json(&t.call(
        "query",
        json!({ "filter": { "types": ["IfcWall"] }, "properties": true }),
    ));
    for row in with["elements"].as_array().unwrap() {
        assert!(row["property_sets"].to_string().contains("Pset_WallCommon"));
    }
    let without = tool_json(&t.call("query", json!({ "filter": { "types": ["IfcWall"] } })));
    for row in without["elements"].as_array().unwrap() {
        assert!(row.get("property_sets").is_none());
    }
}

#[test]
fn mcp_query_invalid_arguments_are_errors() {
    let (s, _) = model(&opts(1, true));
    let mut t = PlumbTools::new(s);
    assert_tool_error(&t.call("query", json!({ "filter": { "types": 5 } })));
    assert_tool_error(&t.call("query", json!({ "filter": { "limit": "many" } })));
}

#[test]
fn mcp_clash_reports_expected_totals() {
    let (s, gen) = model(&opts(2, true));
    let mut t = PlumbTools::new(s);
    let j = tool_json(&t.call(
        "clash",
        json!({ "a": { "types": ["IfcDuctSegment"] }, "b": { "types": ["IfcBeam"] } }),
    ));
    assert_eq!(j["set_a"], json!(gen.ducts));
    assert_eq!(j["set_b"], json!(gen.beams));
    assert_eq!(j["total"], json!(gen.expected_duct_beam_clashes));
    let rows = j["clashes"].as_array().unwrap();
    assert_eq!(rows.len(), gen.expected_duct_beam_clashes);
    for row in rows {
        assert_eq!(row["kind"], "hard");
        assert_eq!(row["a"]["ifc_type"], "IfcDuctSegment");
        assert_eq!(row["b"]["ifc_type"], "IfcBeam");
    }
}

#[test]
fn mcp_clash_default_limit_is_100() {
    // Single set over 3 storeys: slabs touch the columns standing on them and beams touch the
    // columns at their ends, well over 100 contacts. Only 100 rows come back by default.
    let (s, _) = model(&opts(3, true));
    let mut t = PlumbTools::new(s);
    let j = tool_json(&t.call("clash", json!({})));
    let total = j["total"].as_u64().unwrap();
    assert!(total > 100, "expected more than 100 contacts, got {total}");
    assert_eq!(j["clashes"].as_array().unwrap().len(), 100);
    let j150 = tool_json(&t.call("clash", json!({ "limit": 150 })));
    assert_eq!(j150["total"].as_u64().unwrap(), total);
    assert_eq!(
        j150["clashes"].as_array().unwrap().len(),
        150usize.min(total as usize)
    );
}

#[test]
fn mcp_clash_rejects_invalid_arguments() {
    let (s, _) = model(&opts(1, true));
    let mut t = PlumbTools::new(s);
    assert_tool_error(&t.call("clash", json!({ "tolerance": "wide" })));
}

#[test]
fn mcp_render_returns_image_then_exact_text_line() {
    let (s, _) = model(&opts(1, true));
    let id = row_named(&s, "Duct L1-1").id;
    let n = s.index().elements().len();
    let mut t = PlumbTools::new(s);
    let r = t.call(
        "render",
        json!({ "view": "top", "width": 320, "height": 200, "highlight": [format!("#{id}")] }),
    );
    assert!(!r.is_error);
    assert_eq!(r.content.len(), 2);
    let png = png_from_item(&r.content[0]);
    assert_eq!(png_size(&png), (320, 200));
    // The view word is compared case-insensitively; the rest of the line is exact.
    let line = text_of(&r.content[1]).to_lowercase();
    assert_eq!(line, format!("top 320x200, {n} elements, 1 highlighted"));
}

#[test]
fn mcp_render_defaults_to_iso_800_by_600_without_highlight() {
    let (s, _) = model(&opts(1, true));
    let n = s.index().elements().len();
    let mut t = PlumbTools::new(s);
    let r = t.call("render", json!({}));
    assert!(!r.is_error);
    assert_eq!(png_size(&png_from_item(&r.content[0])), (800, 600));
    let line = text_of(&r.content[1]).to_lowercase();
    assert_eq!(line, format!("iso 800x600, {n} elements, 0 highlighted"));
}

#[test]
fn mcp_render_errors() {
    let (s, _) = model(&opts(1, true));
    let mut t = PlumbTools::new(s);
    assert_tool_error(&t.call("render", json!({ "view": "oblique" })));
    assert_tool_error(&t.call("render", json!({ "width": 0 })));
    assert_tool_error(&t.call("render", json!({ "height": 4097 })));
    assert_tool_error(&t.call("render", json!({ "highlight": ["#99999999"] })));
}

#[test]
fn mcp_edit_ops_return_changeset_and_preview_image() {
    let (s, _) = model(&opts(1, true));
    let id = row_named(&s, "Duct L1-1").id;
    let mut t = PlumbTools::new(s);
    let r = t.call(
        "edit",
        json!({ "ops": [{ "op": "set_name", "id": id, "value": "Main supply" }] }),
    );
    assert!(!r.is_error);
    assert_eq!(r.content.len(), 2, "text result then iso preview image");
    let _ = png_from_item(&r.content[1]);
    let j = tool_json(&r);
    assert_eq!(j["changeset"]["modified"], json!([id]));
    assert_eq!(j["undo_depth"], json!(1));
    assert_eq!(j["redo_depth"], json!(0));
}

#[test]
fn mcp_edit_preview_false_returns_text_only() {
    let (s, _) = model(&opts(1, true));
    let id = row_named(&s, "Duct L1-1").id;
    let mut t = PlumbTools::new(s);
    let r = t.call(
        "edit",
        json!({ "ops": [{ "op": "set_name", "id": id, "value": "Quiet" }], "preview": false }),
    );
    assert!(!r.is_error);
    assert_eq!(r.content.len(), 1);
}

#[test]
fn mcp_edit_preview_skipped_when_no_element_has_a_mesh() {
    // A storey is spatial, not an element: editing it gives no preview image.
    let (s, _) = model(&opts(1, true));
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
fn mcp_edit_undo_redo_and_save_flow() {
    let (s, gen) = model(&opts(1, true));
    let id = row_named(&s, "Duct L1-1").id;
    let mut t = PlumbTools::new(s);
    let _ = t.call(
        "edit",
        json!({ "ops": [{ "op": "set_name", "id": id, "value": "Edited" }] }),
    );

    let u = t.call("edit", json!({ "undo": true }));
    assert!(!u.is_error);
    assert_eq!(u.content.len(), 2, "undo previews the restored element");
    let uj = tool_json(&u);
    assert_eq!(
        (uj["undo_depth"].clone(), uj["redo_depth"].clone()),
        (json!(0), json!(1))
    );
    assert_eq!(
        t.session().row(id).unwrap().name.as_deref(),
        Some("Duct L1-1")
    );

    let r = t.call("edit", json!({ "redo": true }));
    assert!(!r.is_error);
    let rj = tool_json(&r);
    assert_eq!(
        (rj["undo_depth"].clone(), rj["redo_depth"].clone()),
        (json!(1), json!(0))
    );
    assert_eq!(t.session().row(id).unwrap().name.as_deref(), Some("Edited"));

    let p = temp_file("mcp_save");
    let sv = t.call("edit", json!({ "save": p.to_str().unwrap() }));
    assert!(!sv.is_error);
    assert_eq!(sv.content.len(), 1, "save returns text only");
    let sj = tool_json(&sv);
    assert_eq!(sj["saved"], json!(p.to_str().unwrap()));
    let bytes = std::fs::metadata(&p).unwrap().len();
    assert_eq!(sj["bytes"], json!(bytes));
    let reopened = Session::open(&p).expect("saved file opens");
    assert_eq!(reopened.row(id).unwrap().name.as_deref(), Some("Edited"));
    assert_eq!(reopened.file().len(), gen.entities);
    std::fs::remove_file(&p).ok();
}

#[test]
fn mcp_edit_nothing_to_undo_or_redo_is_error() {
    let (s, _) = model(&opts(1, true));
    let mut t = PlumbTools::new(s);
    assert_tool_error(&t.call("edit", json!({ "undo": true })));
    assert_tool_error(&t.call("edit", json!({ "redo": true })));
}

#[test]
fn mcp_edit_needs_exactly_one_mode() {
    let (s, _) = model(&opts(1, true));
    let id = row_named(&s, "Duct L1-1").id;
    let mut t = PlumbTools::new(s);
    assert_tool_error(&t.call("edit", json!({})));
    assert_tool_error(&t.call("edit", json!({ "undo": true, "redo": true })));
    assert_tool_error(&t.call(
        "edit",
        json!({ "ops": [{ "op": "set_name", "id": id, "value": "x" }], "undo": true }),
    ));
}

#[test]
fn mcp_edit_failed_ops_are_errors_and_change_nothing() {
    let (s, _) = model(&opts(1, true));
    let mut t = PlumbTools::new(s);
    let r = t.call(
        "edit",
        json!({ "ops": [{ "op": "set_name", "id": 99999999, "value": "x" }] }),
    );
    assert_tool_error(&r);
    let j = tool_json(&t.call("query", json!({})));
    assert_eq!(j["undo_depth"], json!(0));
}

#[test]
fn clash_with_a_b_set_that_matches_nothing_reports_no_clashes() {
    // v0.3.2: a `b` that matches nothing never turns into a single-set test of `a`.
    let (mut s, gen) = model(&opts(2, true));
    let a = types(&["IfcDuctSegment", "IfcBeam"]);
    let rep = s.clash(&ClashSpec {
        a: a.clone(),
        b: Some(types(&["IfcFurnishingElement"])),
        ..Default::default()
    });
    assert_eq!(rep.set_a, gen.ducts + gen.beams);
    assert_eq!(rep.set_b, 0);
    assert_eq!(rep.total, 0);
    assert!(rep.clashes.is_empty());
    // The same `a` on its own is a single-set test and does find the duct/beam clashes.
    let single = s.clash(&ClashSpec {
        a,
        b: None,
        ..Default::default()
    });
    assert!(single.total >= gen.expected_duct_beam_clashes);
    // Through the MCP tool as well.
    let mut tools = PlumbTools::new(s);
    let r = tools.call(
        "clash",
        json!({"a": {"types": ["IfcDuctSegment", "IfcBeam"]}, "b": {"types": ["IfcFurniture"]}}),
    );
    assert!(!r.is_error);
    let Content::Text(t) = &r.content[0] else {
        panic!("clash returns text")
    };
    let v: Value = serde_json::from_str(t).unwrap();
    assert_eq!(v["total"], 0);
    assert_eq!(v["set_b"], 0);
}
