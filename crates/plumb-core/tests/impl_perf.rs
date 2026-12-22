//! Performance measurements on a large generated model (at least 100,000 entities).
//!
//! These tests are ignored by default because they are meant for release builds:
//!   cargo test -p plumb-core --release --test impl_perf -- --ignored --nocapture

use plumb_core::{ClashSpec, EditOp, Query, RenderSpec, Session};
use plumb_gen::{generate, GenOptions};
use std::time::Instant;

/// Model with more than 100,000 entities: 27 storeys of 10 x 10 bays.
fn large_options() -> GenOptions {
    GenOptions {
        storeys: 27,
        bays_x: 10,
        bays_y: 10,
        ducts_per_storey: 4,
        ..GenOptions::default()
    }
}

fn ms(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.0
}

#[test]
#[ignore = "performance measurement; run in release"]
fn perf_large_model_pipeline() {
    let opts = large_options();
    let (text, summary) = generate(&opts);
    assert!(summary.entities >= 100_000, "entities {}", summary.entities);
    let path = std::env::temp_dir().join(format!("plumb_core_perf_{}.ifc", std::process::id()));
    std::fs::write(&path, text.as_bytes()).expect("write model");

    // Open plus summary.
    let start = Instant::now();
    let mut session = Session::open(&path).expect("open");
    let open_ms = ms(start);
    let start = Instant::now();
    let model = session.summary();
    let summary_ms = ms(start);
    assert_eq!(model.entities, summary.entities);

    // A second summary reuses the mesh cache.
    let start = Instant::now();
    let _ = session.summary();
    let summary_cached_ms = ms(start);

    // Clash of all ducts against all beams.
    let spec = ClashSpec {
        a: Query {
            types: vec!["IfcDuctSegment".into()],
            ..Query::default()
        },
        b: Some(Query {
            types: vec!["IfcBeam".into()],
            ..Query::default()
        }),
        ..ClashSpec::default()
    };
    let start = Instant::now();
    let report = session.clash(&spec);
    let clash_ms = ms(start);
    assert_eq!(report.total, summary.expected_duct_beam_clashes);

    // One render at 800x600 (meshes are cached).
    let start = Instant::now();
    let image = session
        .render(&RenderSpec {
            width: Some(800),
            height: Some(600),
            ..RenderSpec::default()
        })
        .expect("render");
    let render_ms = ms(start);
    assert_eq!((image.width, image.height), (800, 600));

    // An edit plus its undo.
    let wall = session.search(&Query {
        name: Some("W-L1-S".into()),
        ..Query::default()
    })[0]
        .id;
    let start = Instant::now();
    session
        .apply(&[EditOp::SetName {
            id: wall,
            value: Some("Perf wall".into()),
        }])
        .expect("apply");
    session.undo().expect("undo");
    let edit_undo_ms = ms(start);

    std::fs::remove_file(&path).ok();
    println!(
        "perf: entities={} elements={} open_ms={open_ms:.1} summary_ms={summary_ms:.1} \
         summary_cached_ms={summary_cached_ms:.1} clash_ms={clash_ms:.1} clashes={} \
         render_800x600_ms={render_ms:.1} edit_undo_ms={edit_undo_ms:.1}",
        summary.entities, model.elements, report.total
    );
}
