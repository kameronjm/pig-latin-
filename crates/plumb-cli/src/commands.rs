//! Implementations of the `plumb` subcommands other than `bench`.

use std::fs;
use std::io::{self, Write};
use std::path::Path;

use anyhow::{anyhow, bail, Context, Result};
use plumb_core::{
    ClashReport, ClashSpec, EditOp, ElementDetails, LoadingTools, Query, RenderSpec, Session,
};
use plumb_gen::{GenOptions, GenSummary};
use plumb_mcp::Server;
use serde_json::json;

use crate::output::{
    check_non_negative, describe_bounds, describe_element, describe_row, describe_value,
    escape_text, file_goes_to, parse_prop, print_json, shown, split_types, stdout, warn,
};

/// Exit status of a successful command.
const OK: u8 = 0;
/// Exit status of `clash --fail-on-clash` when clashes were found.
const CLASHES_FOUND: u8 = 2;
/// Exit status of `clash --fail-on-clash` when no clash was found and nothing was checked (v0.5.0):
/// set A is empty, or `--b` is given and set B is empty. "No clash" would mean nothing then.
const NOTHING_CHECKED: u8 = 3;

/// Opens a model file, adding the path to any error message.
fn read(file: &Path) -> Result<Session> {
    Session::open(file).with_context(|| format!("cannot open '{}'", file.display()))
}

/// Opens a model file for every command but `info`, which tells all about it. When a Revit file
/// could only be read in part, a warning says so (v0.5.0): "0 clashes" is no all-clear then.
fn open(file: &Path) -> Result<Session> {
    let session = read(file)?;
    if session.source().is_some_and(|source| source.partial) {
        let name = file.display();
        warn(&format!(
            "only a part of '{name}' could be read, so elements may be missing or wrong; plumb info says why"
        ));
    }
    Ok(session)
}

/// Writes a line of human-readable output on stdout.
macro_rules! say {
    ($($arg:tt)*) => {{
        let mut out = stdout();
        writeln!(out, $($arg)*)?;
    }};
}

/// `plumb info`: model summary.
pub fn info(file: &Path, json: bool) -> Result<u8> {
    let mut session = read(file)?;
    let summary = session.summary();
    if json {
        print_json(&summary)?;
        return Ok(OK);
    }
    say!("file: {}", shown(file));
    if let Some(source) = &summary.source {
        let version = source
            .version
            .map_or_else(|| "unknown".to_string(), |v| v.to_string());
        let build = escape_text(source.build.as_deref().unwrap_or("unknown"));
        say!(
            "source: Revit {}, build {}, read with {}",
            version,
            build,
            escape_text(&source.reader)
        );
        if source.partial {
            say!("partial read: the model is incomplete; the notes below say why");
        }
        for note in &source.notes {
            say!("note: {}", escape_text(note));
        }
    }
    if let Some(project) = &summary.project {
        say!("project: {}", escape_text(project));
    }
    say!("schema: {}", escape_text(&summary.schema));
    say!("entities: {}", summary.entities);
    say!("elements: {}", summary.elements);
    // (v0.5.0) Each hint is a line of its own, right after the count it is about.
    for hint in &summary.hints {
        say!("hint: {}", escape_text(hint));
    }
    say!("spatial: {}", summary.spatial);
    say!(
        "length unit: {} m per model unit",
        summary.length_unit_scale
    );
    say!("storeys: {}", summary.storeys.len());
    for storey in &summary.storeys {
        let name = escape_text(storey.name.as_deref().unwrap_or("-"));
        match storey.elevation {
            Some(e) => say!("  {name} elevation {e:.3} m"),
            None => say!("  {name} elevation -"),
        }
    }
    say!("types: {}", summary.counts_by_type.len());
    for (ty, count) in &summary.counts_by_type {
        say!("  {} {count}", escape_text(ty));
    }
    say!("bounds: {}", describe_bounds(summary.bounds));
    Ok(OK)
}

/// Arguments of `plumb search`.
pub struct SearchArgs {
    pub types: Vec<String>,
    pub name: Option<String>,
    pub storey: Option<String>,
    pub guids: Vec<String>,
    pub prop: Option<String>,
    pub limit: Option<usize>,
    /// (v0.5.0) Everything about each element instead of its row.
    pub details: bool,
    /// (v0.5.0) Part of the description, as `Query::description` matches it.
    pub description: Option<String>,
}

/// The JSON document of `plumb search --details`: a `SearchPage` with details for rows.
#[derive(serde::Serialize)]
struct DetailedPage {
    count: usize,
    truncated: bool,
    elements: Vec<ElementDetails>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    hints: Vec<String>,
}

/// `plumb search`: elements matching every given filter.
pub fn search(file: &Path, args: SearchArgs, json: bool) -> Result<u8> {
    let mut session = open(file)?;
    let property = args.prop.as_deref().map(parse_prop).transpose()?;
    // (v0.5.0) Each `--type` may hold several comma-separated names.
    let mut types = Vec::new();
    for list in &args.types {
        types.extend(split_types("--type", list)?);
    }
    // (v0.5.0) An empty text is no condition, as in the JSON form of a filter.
    let given = |text: Option<String>| text.filter(|text| !text.is_empty());
    let query = Query {
        types,
        name: given(args.name),
        global_ids: args.guids,
        storey: given(args.storey),
        description: given(args.description),
        property,
        limit: args.limit,
    };
    // (v0.4.2) `count` is every match; `elements` holds the first `limit` of them.
    let page = session.search_page(&query);
    let details: Vec<ElementDetails> = if args.details {
        page.elements
            .iter()
            .filter_map(|row| session.details(row.id))
            .collect()
    } else {
        Vec::new()
    };
    if json {
        if args.details {
            print_json(&DetailedPage {
                count: page.count,
                truncated: page.truncated,
                elements: details,
                hints: page.hints,
            })?;
        } else {
            print_json(&page)?;
        }
        return Ok(OK);
    }
    if page.truncated {
        say!(
            "{} element(s) (showing {})",
            page.count,
            page.elements.len()
        );
    } else {
        say!("{} element(s)", page.count);
    }
    // (v0.5.0) Why nothing matched, one line per hint.
    for hint in &page.hints {
        say!("hint: {}", escape_text(hint));
    }
    if args.details {
        for element in &details {
            say!("");
            say_details(element)?;
        }
        return Ok(OK);
    }
    for row in &page.elements {
        say!("{}", describe_row(row));
    }
    Ok(OK)
}

/// The JSON document of `plumb show`.
#[derive(serde::Serialize)]
struct Shown<'a> {
    elements: &'a [ElementDetails],
}

/// `plumb show` (v0.5.0): the details of the given elements. Every reference is resolved before
/// anything is printed.
pub fn show(file: &Path, references: &[String], json: bool) -> Result<u8> {
    let mut session = open(file)?;
    let mut elements = Vec::with_capacity(references.len());
    for reference in references {
        let details = session
            .resolve(reference)
            .and_then(|id| session.details(id))
            .ok_or_else(|| anyhow!("{}", session.unresolved_message(reference)))?;
        elements.push(details);
    }
    if json {
        print_json(&Shown {
            elements: &elements,
        })?;
        return Ok(OK);
    }
    for (i, details) in elements.iter().enumerate() {
        if i > 0 {
            say!("");
        }
        say_details(details)?;
    }
    Ok(OK)
}

/// Prints everything about an element, as `show` and `search --details` do.
fn say_details(details: &ElementDetails) -> Result<()> {
    say!("{}", describe_row(&details.row));
    for (label, text) in [
        ("description", &details.description),
        ("object type", &details.object_type),
        ("tag", &details.tag),
    ] {
        if let Some(text) = text {
            say!("  {label}: {}", escape_text(text));
        }
    }
    // (v0.5.0) What it is made of, how large it says it is, and where it sits.
    if !details.materials.is_empty() {
        let layers: Vec<String> = details
            .materials
            .iter()
            .map(|m| match m.thickness {
                Some(thickness) => format!("'{}' {thickness:.3} m", escape_text(&m.name)),
                None => format!("'{}'", escape_text(&m.name)),
            })
            .collect();
        say!("  materials: {}", layers.join(", "));
    }
    if let Some(size) = details.size {
        say!(
            "  size: {:.3} m wide, {:.3} m high",
            size.width,
            size.height
        );
    }
    if let Some(host) = &details.host {
        say!("  in: {}", describe_element(host));
    }
    say!("  bounds: {}", describe_bounds(details.bounds));
    if details.parts > 0 {
        let parts = match details.parts {
            1 => "1 part".to_string(),
            n => format!("{n} parts"),
        };
        say!("  shape: none of its own; the bounds are those of its {parts}");
    }
    if details.box_shape {
        say!("  shape: drawn as its bounding box, because rvt-rs could not decode its shape");
    }
    for set in &details.property_sets {
        let origin = if set.from_type {
            " (from the type)"
        } else {
            ""
        };
        say!("  {}{origin}", escape_text(&set.name));
        for (name, value) in &set.properties {
            say!("    {} = {}", escape_text(name), describe_value(value));
        }
    }
    Ok(())
}

/// Arguments of `plumb clash`.
pub struct ClashArgs {
    pub a: Option<String>,
    pub b: Option<String>,
    pub tolerance: Option<f64>,
    pub clearance: Option<f64>,
    pub limit: Option<usize>,
    pub fail_on_clash: bool,
}

/// Parses an optional comma-separated type list into a query; a blank name is an error (v0.5.0).
fn type_query(flag: &str, list: Option<&str>) -> Result<Option<Query>> {
    let Some(list) = list else {
        return Ok(None);
    };
    Ok(Some(Query {
        types: split_types(flag, list)?,
        ..Query::default()
    }))
}

/// The exit status of `clash --fail-on-clash` (v0.5.0): 2 when there are clashes, 3 when there
/// are none and nothing was checked, else 0. Set B counts only when it was asked for.
fn fail_status(report: &ClashReport, single_set: bool) -> u8 {
    let nothing_checked = report.set_a == 0 || (!single_set && report.set_b == 0);
    if report.total > 0 {
        CLASHES_FOUND
    } else if nothing_checked {
        NOTHING_CHECKED
    } else {
        OK
    }
}

/// `plumb clash`: hard clashes and clearance violations.
pub fn clash(file: &Path, args: ClashArgs, json: bool) -> Result<u8> {
    let mut session = open(file)?;
    let tolerance = check_non_negative("--tolerance", args.tolerance.unwrap_or(0.0))?;
    let clearance = args
        .clearance
        .map(|c| check_non_negative("--clearance", c))
        .transpose()?;
    let a = type_query("--a", args.a.as_deref())?.unwrap_or_default();
    let b = type_query("--b", args.b.as_deref())?;
    let single_set = b.is_none();
    let spec = ClashSpec {
        a,
        b,
        tolerance,
        clearance,
        limit: args.limit,
    };
    let report = session.clash(&spec);
    if json {
        print_json(&report)?;
    } else {
        // (v0.5.0) Without --b, set A is checked against itself, and the line says so.
        if single_set {
            say!(
                "set A: {} element(s), checked against each other",
                report.set_a
            );
        } else {
            say!(
                "set A: {} element(s); set B: {} element(s)",
                report.set_a,
                report.set_b
            );
        }
        say!(
            "clashes: {} (showing {})",
            report.total,
            report.clashes.len()
        );
        // (v0.5.0) Box shapes count every clash, listed or not; hints come before the clashes.
        if report.box_shapes > 0 {
            say!(
                "box shapes: {} of these clashes involve an element drawn as its bounding box, so they are possible clashes",
                report.box_shapes
            );
        }
        for hint in &report.hints {
            say!("hint: {}", escape_text(hint));
        }
        for c in &report.clashes {
            // (v0.5.0) A hard clash says how much it overlaps; a clearance violation how far. When
            // only the box of an element is known, the overlap is that of the box, not of the
            // element, so it is not called hard.
            let measure = match c.overlap {
                Some(overlap) if c.box_shape => format!("Possible overlap {overlap:.4} m"),
                Some(overlap) => format!("Hard overlap {overlap:.4} m"),
                None => format!("Clearance distance {:.4} m", c.distance),
            };
            say!(
                "  {} <-> {}  {measure} at ({:.3}, {:.3}, {:.3}){}",
                describe_element(&c.a),
                describe_element(&c.b),
                c.point[0],
                c.point[1],
                c.point[2],
                if c.box_shape { " [box shape]" } else { "" }
            );
        }
    }
    if args.fail_on_clash {
        return Ok(fail_status(&report, single_set));
    }
    Ok(OK)
}

/// Arguments of `plumb render`.
pub struct RenderArgs {
    pub view: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub highlight: Vec<String>,
    pub focus: Vec<String>,
    /// The two elements of `--clash`, or none.
    pub clash: Vec<String>,
}

/// `plumb render`: writes a PNG and prints its path. Refuses a Revit output before anything is
/// opened or written (v0.4.1).
pub fn render(file: &Path, output: &Path, args: RenderArgs) -> Result<u8> {
    file_goes_to(output);
    plumb_core::check_write_target(output)?;
    let clash = match args.clash.len() {
        0 => None,
        n => Some(<[String; 2]>::try_from(args.clash).map_err(|_| {
            anyhow!("--clash takes two elements and can be given once, but there are {n}")
        })?),
    };
    let mut session = open(file)?;
    let spec = RenderSpec {
        view: args.view,
        width: args.width,
        height: args.height,
        highlight: args.highlight,
        focus: args.focus,
        dim_others: None,
        clash,
    };
    let image = session.render(&spec)?;
    let png = image.to_png();
    if png.is_empty() {
        bail!("cannot encode the image as PNG");
    }
    plumb_core::write_file(output, |out| out.write_all(&png))
        .with_context(|| format!("cannot write '{}'", output.display()))?;
    say!("{}", shown(output));
    Ok(OK)
}

/// `plumb edit`: applies a JSON list of operations as one transaction and writes the result.
pub fn edit(file: &Path, ops_path: &Path, output: &Path, json: bool) -> Result<u8> {
    file_goes_to(output);
    let mut session = open(file)?;
    let bytes = fs::read(ops_path)
        .with_context(|| format!("cannot read ops file '{}'", ops_path.display()))?;
    let text = decode_ops(&bytes)
        .map_err(|why| anyhow!("cannot read ops file '{}': {why}", ops_path.display()))?;
    let ops: Vec<EditOp> = serde_json::from_str(&text)
        .with_context(|| format!("invalid ops JSON in '{}'", ops_path.display()))?;
    let before = session.belongings();
    let changeset = session.apply(&ops)?;
    let hints = session.left_behind(&before);
    session
        .save(output)
        .with_context(|| format!("cannot write '{}'", output.display()))?;
    let entities = session.file().len();
    if json {
        let mut told = json!({ "changeset": changeset, "entities": entities });
        add_hints(&mut told, &hints);
        print_json(&told)?;
    } else {
        say!(
            "applied {} operation(s) to '{}': added {}, modified {}, removed {}",
            ops.len(),
            shown(file),
            changeset.added.len(),
            changeset.modified.len(),
            changeset.removed.len()
        );
        say!("wrote '{}' ({} entities)", shown(output), entities);
        for hint in &hints {
            say!("hint: {}", escape_text(hint));
        }
    }
    Ok(OK)
}

/// Puts hints into a JSON document, when there are any (v0.5.0).
fn add_hints(document: &mut serde_json::Value, hints: &[String]) {
    if !hints.is_empty() {
        document["hints"] = json!(hints);
    }
}

/// Decodes an ops file (v0.5.0): UTF-8 with or without a byte order mark, or UTF-16 that starts
/// with one, little or big endian (what Windows PowerShell writes). Any other bytes are an error.
fn decode_ops(bytes: &[u8]) -> std::result::Result<String, &'static str> {
    const UTF8: &str = "stream did not contain valid UTF-8";
    const UTF16: &str = "stream did not contain valid UTF-16";
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return std::str::from_utf8(rest)
            .map(str::to_owned)
            .map_err(|_| UTF8);
    }
    let utf16 = |rest: &[u8], unit: fn([u8; 2]) -> u16| {
        if !rest.len().is_multiple_of(2) {
            return Err(UTF16);
        }
        let units: Vec<u16> = rest
            .chunks_exact(2)
            .map(|pair| unit([pair[0], pair[1]]))
            .collect();
        String::from_utf16(&units).map_err(|_| UTF16)
    };
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        return utf16(rest, u16::from_le_bytes);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        return utf16(rest, u16::from_be_bytes);
    }
    std::str::from_utf8(bytes)
        .map(str::to_owned)
        .map_err(|_| UTF8)
}

/// `plumb convert` (v0.4): writes the model of a Revit or IFC file as IFC. Refuses a Revit target
/// through `Session::save`, so nothing is written then.
pub fn convert(file: &Path, output: &Path, json: bool) -> Result<u8> {
    file_goes_to(output);
    let session = open(file)?;
    // (v0.4.2) The number of bytes written, as `Session::save` counts them.
    let bytes = session
        .save(output)
        .with_context(|| format!("cannot write '{}'", output.display()))?;
    let entities = session.file().len();
    let elements = session.index().elements().len();
    let hints: Vec<String> = session.box_shape_hint().into_iter().collect();
    if json {
        let mut told = json!({
            "source": session.source(),
            "entities": entities,
            "elements": elements,
            "bytes": bytes,
        });
        add_hints(&mut told, &hints);
        print_json(&told)?;
    } else {
        say!(
            "wrote '{}' ({} entities, {} elements)",
            shown(output),
            entities,
            elements
        );
        for hint in &hints {
            say!("hint: {}", escape_text(hint));
        }
    }
    Ok(OK)
}

/// Arguments of `plumb gen`; `None` keeps the `GenOptions::default()` value.
pub struct GenArgs {
    pub storeys: Option<u32>,
    pub bays_x: Option<u32>,
    pub bays_y: Option<u32>,
    pub bay_size: Option<f64>,
    pub storey_height: Option<f64>,
    pub ducts: Option<u32>,
    pub no_clash_ducts: bool,
    pub metres: bool,
    pub seed: Option<u64>,
}

/// Builds the generator options from the flags, rejecting values that cannot describe a building.
fn gen_options(args: &GenArgs) -> Result<GenOptions> {
    let mut opts = GenOptions::default();
    if let Some(v) = args.storeys {
        opts.storeys = v;
    }
    if let Some(v) = args.bays_x {
        opts.bays_x = v;
    }
    if let Some(v) = args.bays_y {
        opts.bays_y = v;
    }
    if let Some(v) = args.bay_size {
        opts.bay_size = v;
    }
    if let Some(v) = args.storey_height {
        opts.storey_height = v;
    }
    if let Some(v) = args.ducts {
        opts.ducts_per_storey = v;
    }
    if let Some(v) = args.seed {
        opts.seed = v;
    }
    opts.clash_ducts = !args.no_clash_ducts;
    opts.millimetres = !args.metres;
    if opts.storeys == 0 {
        bail!("--storeys must be at least 1");
    }
    if opts.bays_x == 0 || opts.bays_y == 0 {
        bail!("--bays-x and --bays-y must be at least 1");
    }
    for (flag, value) in [
        ("--bay-size", opts.bay_size),
        ("--storey-height", opts.storey_height),
    ] {
        if !value.is_finite() || value <= 0.0 {
            bail!("{flag} must be a finite number > 0, got {value}");
        }
    }
    Ok(opts)
}

/// `plumb gen`: writes a synthetic IFC4 building. Refuses a Revit output before writing (v0.4.1).
pub fn gen(output: &Path, args: GenArgs, json: bool) -> Result<u8> {
    file_goes_to(output);
    plumb_core::check_write_target(output)?;
    let opts = gen_options(&args)?;
    let (text, summary) = plumb_gen::generate(&opts);
    plumb_core::write_file(output, |out| out.write_all(text.as_bytes()))
        .with_context(|| format!("cannot write '{}'", output.display()))?;
    if json {
        print_json(&gen_summary_json(&summary))?;
    } else {
        say!("wrote '{}'", shown(output));
        say!(
            "storeys {}, columns {}, beams {}, slabs {}, walls {}, doors {}",
            summary.storeys,
            summary.columns,
            summary.beams,
            summary.slabs,
            summary.walls,
            summary.doors
        );
        say!(
            "ducts {}, expected duct/beam clashes {}, entities {}",
            summary.ducts,
            summary.expected_duct_beam_clashes,
            summary.entities
        );
    }
    Ok(OK)
}

/// The generation summary as a JSON object keyed by its field names.
fn gen_summary_json(s: &GenSummary) -> serde_json::Value {
    json!({
        "storeys": s.storeys,
        "columns": s.columns,
        "beams": s.beams,
        "slabs": s.slabs,
        "walls": s.walls,
        "doors": s.doors,
        "ducts": s.ducts,
        "expected_duct_beam_clashes": s.expected_duct_beam_clashes,
        "entities": s.entities,
    })
}

/// `plumb mcp`: serves a model over MCP on stdin and stdout until stdin closes. The server
/// answers while the model is still loading; without a file, the client opens one (v0.5.0).
/// When stdin closes, the load of `file` is waited for, and a file that does not open is an
/// error. A transport error (such as a closed stdout) ends the command at once, without waiting
/// for the load.
pub fn mcp(file: Option<&Path>) -> Result<u8> {
    let mut server = Server::new(match file {
        Some(file) => LoadingTools::open(file),
        None => LoadingTools::empty(),
    });
    let stdin = io::stdin();
    server
        .serve(stdin.lock(), stdout())
        .context("MCP transport failed")?;
    server.handler_mut().outcome().map_err(anyhow::Error::msg)?;
    Ok(OK)
}
