//! `plumb bench`: in-process timings of the parse, index, geometry, clash, render and write
//! stages, reported as medians over repeated runs.

use std::fs;
use std::io::Write;
use std::path::Path;
use std::time::Instant;

use anyhow::{bail, Context, Result};
use plumb_clash::{ClashEngine, ClashTest};
use plumb_core::{Mesh, Session};
use plumb_geom::GeomOptions;
use plumb_ifc::IfcIndex;
use plumb_render::{color_for_type, render, RenderItem, RenderOptions};
use plumb_rvt::RevitImport;
use plumb_step::EntityId;
use plumb_step::StepFile;
use serde_json::json;

use crate::output::{print_json, shown};

/// Repetitions per stage when `--runs` is absent.
const DEFAULT_RUNS: usize = 5;

/// Median of a non-empty list of durations in milliseconds.
fn median(mut values: Vec<f64>) -> f64 {
    values.sort_by(f64::total_cmp);
    let n = values.len();
    if n % 2 == 1 {
        values[n / 2]
    } else {
        (values[n / 2 - 1] + values[n / 2]) / 2.0
    }
}

/// Runs `stage` once and then `runs - 1` more times (at least once in total), returning the
/// median time in milliseconds and the result of the last run.
fn timed<T>(runs: usize, mut stage: impl FnMut() -> T) -> (f64, T) {
    let mut times = Vec::with_capacity(runs.max(1));
    let start = Instant::now();
    let mut last = stage();
    times.push(start.elapsed().as_secs_f64() * 1000.0);
    for _ in 1..runs {
        let start = Instant::now();
        last = stage();
        times.push(start.elapsed().as_secs_f64() * 1000.0);
    }
    (median(times), last)
}

/// Runs the Revit import `runs` times on a copy of `bytes` (the copy is made outside the timed
/// part) and returns the median time in milliseconds and the result of the last run.
fn timed_import(bytes: &[u8], runs: usize) -> Result<(f64, RevitImport)> {
    let mut times = Vec::with_capacity(runs);
    let mut last = None;
    for _ in 0..runs {
        let input = bytes.to_vec();
        let start = Instant::now();
        let import = plumb_rvt::import_bytes(input)?;
        times.push(start.elapsed().as_secs_f64() * 1000.0);
        last = Some(import);
    }
    match last {
        Some(import) => Ok((median(times), import)),
        None => bail!("--runs must be at least 1"),
    }
}

/// The timings of one `plumb bench` run.
struct Report {
    bytes: u64,
    runs: usize,
    source_format: &'static str,
    import_ms: Option<f64>,
    step_bytes: u64,
    entities: usize,
    elements: usize,
    meshes: usize,
    clashes: usize,
    parse_ms: f64,
    index_ms: f64,
    geometry_ms: f64,
    clash_ms: f64,
    render_ms: f64,
    write_ms: f64,
}

/// `plumb bench FILE [--runs N] [--json]`.
pub fn run(file: &Path, runs: Option<usize>, json: bool) -> Result<u8> {
    let runs = runs.unwrap_or(DEFAULT_RUNS);
    if runs == 0 {
        bail!("--runs must be at least 1");
    }
    let bytes = fs::read(file).with_context(|| format!("cannot read '{}'", file.display()))?;
    let report = if plumb_rvt::is_revit(&bytes) {
        // The import stage runs `runs` times; the later stages use the session built from the
        // STEP text of the last import, so the file is imported exactly `runs` times.
        let (import_ms, import) = timed_import(&bytes, runs)
            .with_context(|| format!("cannot open '{}'", file.display()))?;
        let session = Session::from_file(StepFile::parse(&import.step)?);
        measure(
            &bytes,
            &import.step,
            &session,
            runs,
            ("revit", Some(import_ms)),
        )
    } else {
        let session =
            Session::open(file).with_context(|| format!("cannot open '{}'", file.display()))?;
        measure(&bytes, &bytes, &session, runs, ("ifc", None))
    };
    if json {
        print_json(&json!({
            "file": file.to_string_lossy(),
            "bytes": report.bytes,
            "runs": report.runs,
            "source_format": report.source_format,
            "import_ms": report.import_ms,
            "step_bytes": report.step_bytes,
            "entities": report.entities,
            "elements": report.elements,
            "meshes": report.meshes,
            "clashes": report.clashes,
            "parse_ms": report.parse_ms,
            "index_ms": report.index_ms,
            "geometry_ms": report.geometry_ms,
            "clash_ms": report.clash_ms,
            "render_ms": report.render_ms,
            "write_ms": report.write_ms,
            "parse_mb_per_s": report.step_bytes as f64 / 1e6 / (report.parse_ms.max(1e-9) / 1000.0),
        }))?;
    } else {
        let mut out = crate::output::stdout();
        writeln!(out, "file: {}", shown(file))?;
        writeln!(
            out,
            "bytes: {}, entities: {}, elements: {}, meshes: {}, clashes: {}",
            report.bytes, report.entities, report.elements, report.meshes, report.clashes
        )?;
        writeln!(out, "median of {} run(s):", report.runs)?;
        if let Some(import_ms) = report.import_ms {
            writeln!(out, "  import    {:>10.3} ms", import_ms)?;
        }
        writeln!(out, "  parse     {:>10.3} ms", report.parse_ms)?;
        writeln!(out, "  index     {:>10.3} ms", report.index_ms)?;
        writeln!(out, "  geometry  {:>10.3} ms", report.geometry_ms)?;
        writeln!(out, "  clash     {:>10.3} ms", report.clash_ms)?;
        writeln!(out, "  render    {:>10.3} ms", report.render_ms)?;
        writeln!(out, "  write     {:>10.3} ms", report.write_ms)?;
    }
    Ok(0)
}

/// Times each stage. `parse_input` is the STEP text (the file itself for IFC) that the parse
/// stage parses; the session supplies the already-parsed file and index. `format` is the source
/// format and the import time, if any.
fn measure(
    bytes: &[u8],
    parse_input: &[u8],
    session: &Session,
    runs: usize,
    format: (&'static str, Option<f64>),
) -> Report {
    let (parse_ms, _) = timed(runs, || StepFile::parse(parse_input).map(|f| f.len()));
    let (index_ms, _) = timed(runs, || IfcIndex::build(session.file()).elements().len());

    let index = session.index();
    let products: Vec<(EntityId, Vec<EntityId>)> = index
        .elements()
        .iter()
        .map(|e| (e.id, index.openings(e.id)))
        .collect();
    let types: Vec<String> = index
        .elements()
        .iter()
        .map(|e| e.ifc_type.clone())
        .collect();
    let opts = GeomOptions {
        length_scale: index.length_scale(),
        angle_scale: index.angle_scale(),
        ..GeomOptions::default()
    };
    let file_ref = session.file();
    let (geometry_ms, results) = timed(runs, || {
        plumb_geom::product_meshes_without_openings(file_ref, &products, &opts)
    });
    // Elements with a mesh, in element order, paired with their type for colouring.
    let meshed: Vec<(EntityId, &str, Mesh)> = results
        .into_iter()
        .zip(types.iter())
        .filter_map(|((id, result), ty)| match result {
            Ok(Some(mesh)) => Some((id, ty.as_str(), mesh)),
            _ => None,
        })
        .collect();
    let meshes = meshed.len();

    let clash_ids: Vec<plumb_clash::ElemId> = meshed.iter().map(|(id, _, _)| *id).collect();
    let (clash_ms, clashes) = timed(runs, || {
        let engine = ClashEngine::new(meshed.iter().map(|(id, _, m)| (*id, m)));
        let test = ClashTest {
            name: "bench".to_owned(),
            set_a: clash_ids.clone(),
            tolerance: 0.0,
            ..ClashTest::default()
        };
        engine.run(&test).len()
    });

    let (render_ms, _) = timed(runs, || {
        let items: Vec<RenderItem> = meshed
            .iter()
            .map(|(_, ty, m)| RenderItem {
                mesh: m,
                color: color_for_type(ty),
                highlight: false,
            })
            .collect();
        render(&items, &RenderOptions::default()).pixels.len()
    });

    let (write_ms, _) = timed(runs, || session.file().to_step_string().len());

    Report {
        bytes: bytes.len() as u64,
        runs,
        source_format: format.0,
        import_ms: format.1,
        step_bytes: parse_input.len() as u64,
        entities: session.file().len(),
        elements: products.len(),
        meshes,
        clashes,
        parse_ms,
        index_ms,
        geometry_ms,
        clash_ms,
        render_ms,
        write_ms,
    }
}
