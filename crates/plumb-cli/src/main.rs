#![forbid(unsafe_code)]
//! The `plumb` command-line binary: inspect, search, show, clash-check, render, edit, convert,
//! generate and serve Revit and IFC models. Contract: docs/ARCHITECTURE.md, section "plumb-cli: the `plumb` binary".
//!
//! Every failure prints `error: <message>` on stderr and exits with status 1. The only other
//! non-zero statuses are 2 and 3, used by `clash --fail-on-clash` after the report has been
//! printed (v0.5.0: 3 when nothing was checked).

mod bench;
mod commands;
mod output;

use std::io::{self, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use clap::error::ErrorKind;
use clap::{Parser, Subcommand};

/// The end of `plumb --help` (v0.5.0): enough to use every command without a second help page. A
/// test runs the examples and looks for the keys in the output.
const MAIN_HELP: &str = r#"Examples:
  plumb info tower.rvt
  plumb search tower.rvt --type IfcDoor --storey "Level 2" --limit 20
  plumb search tower.rvt --prop Pset_WallCommon.IsExternal=true --details
  plumb search tower.rvt --name "Stair 2" --details --json
  plumb show tower.rvt 687
  plumb clash tower.rvt --a IfcDuctSegment --b IfcBeam --tolerance 0.01
  plumb render tower.rvt -o clash.png --clash 687 489
  plumb render tower.rvt -o duct.png --highlight 687 --focus 687 --view iso
  plumb convert tower.rvt -o tower.ifc
  plumb edit tower.rvt --ops edits.json -o edited.ifc

An element is given by the number after the # in the output, by its GlobalId, or by its Revit
element id, as in eid:493612. Lengths are in metres, but the values of properties are as the file
has them. "plumb edit --help" lists the edits.

Exit status: 0 when the command worked, 1 on an error, and with clash --fail-on-clash 2 when
clashes were found or 3 when nothing was checked (see "plumb clash --help").

With --json, the output is one JSON document:
  search   "count", "truncated", "elements": "id", "global_id", "ifc_type", "name", "storey"
  show     "elements" as in search, each also with "object_type", "tag", "bounds": "min", "max",
           and "property_sets": "name", "properties"; search --details gives the same
  clash    "total", "clashes": "a", "b", "kind", "overlap", "distance", "point""#;

/// The end of `plumb edit --help` (v0.5.0): one example of every operation. A test reads them.
const EDIT_HELP: &str = r#"Operations. The file holds a list of these; either all of them are applied or none:
  {"op":"set_name","id":609,"value":"New name"}
  {"op":"set_description","id":609,"value":"Check with structure"}
  {"op":"set_object_type","id":609,"value":"New type name"}
  {"op":"set_tag","id":609,"value":"W-101"}
  {"op":"move","id":609,"delta":[0.5,0,0]}
  {"op":"set_property","id":609,"pset":"Pset_WallCommon","name":"FireRating","value":"1 HR"}
  {"op":"remove_property","id":609,"pset":"Pset_WallCommon","name":"FireRating"}
  {"op":"delete","id":609}

The id is the number after the # in the output of search and show. A null value clears a name,
description, object type or tag. A property value is text, a number, true or false.

A move is in metres, along the axes of the model, as in the bounds that show prints. What belongs to
the element goes along: its openings with their doors and windows, its parts, ports and coverings, and
with a storey what is on it. A door or window takes its opening along. Nothing else moves.

A delete takes the openings of the element along. The doors and windows in them stay, and so do its
parts, what is on a storey that is deleted, and the opening of a door or window that is deleted; the
output names what stays."#;

/// The end of `plumb search --help` (v0.5.0).
const SEARCH_HELP: &str = r#"Examples:
  plumb search model.rvt --type IfcDoor --storey "Level 2"
  plumb search model.rvt --type IfcWall,IfcDoor --description "fire"
  plumb search model.rvt --prop Pset_WallCommon.IsExternal=true --json
  plumb search model.rvt --type IfcWall --prop FireRating=

An element must match every option that is given. Upper and lower case count as the same, except
in a GlobalId. Several types in one --type are separated by commas, as in IfcWall,IfcDoor. With
nothing after the =, --prop finds the elements that have no value for the property."#;

/// The end of `plumb clash --help` (v0.5.0). The words "at", "overlap" and the exit statuses are
/// the ones the output uses.
const CLASH_HELP: &str = r#"Example:
  plumb clash model.rvt --a IfcDuctSegment,IfcPipeSegment --b IfcBeam --tolerance 0.01

At tolerance 0, elements that only touch are clashes too; 0.01 leaves those out. Elements that
belong together are not checked against each other: a door or a window and the wall or roof it sits
in, an element and its own parts, and what the file itself joins, such as a pipe and its fitting,
two walls at a corner, or a floor and its finish. Many files do not say which walls are joined.

The worst clash comes first, those with an element that is only known as a box last; equal ones are
in the order of their numbers. "overlap" (shown as "Hard overlap") is how deep the clash is: the
narrowest width of what the two elements have in common. For a pipe through a wall that is the
thickness of the wall or of the pipe, whichever is less; for a pipe in a hole that is a little too
narrow, the thickness of the ring that they share. The "at" point is the middle of the box that
their bounding boxes have in common.

In the JSON, a clash of the "kind" "clearance" has a "distance" and no "overlap".

With --fail-on-clash the exit status is 2 when clashes are found, and 3 when none is found and
nothing was checked (set A is empty, or --b is given and set B is empty). Without it, it is 0."#;

/// Command-line interface of `plumb`.
#[derive(Debug, Parser)]
#[command(
    name = "plumb",
    version,
    about = "Inspect, search, clash-check, render, edit and convert Revit and IFC building models",
    after_help = MAIN_HELP
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

/// Reads a length (v0.5.0). `5cm` and `0,05` are what people write first, so the error says how.
fn metres(text: &str) -> Result<f64, String> {
    let wrong = |_| "a length is a number of metres, such as 0.05".to_string();
    text.trim().parse().map_err(wrong)
}

/// The subcommands.
#[derive(Debug, Subcommand)]
enum Command {
    /// Print an overview of a Revit or IFC model.
    Info {
        /// Revit (.rvt, .rfa) or IFC file (STEP Part 21).
        file: PathBuf,
        /// Print the model summary as one JSON document.
        #[arg(long)]
        json: bool,
    },
    /// Search elements by type, name, storey, GlobalId or property.
    #[command(after_help = SEARCH_HELP)]
    Search {
        /// Revit (.rvt, .rfa) or IFC file.
        file: PathBuf,
        /// IFC type, such as IfcWall, with its subtypes too. Several are separated by commas,
        /// as in IfcWall,IfcDoor; the option can be repeated.
        #[arg(long = "type", value_name = "T")]
        types: Vec<String>,
        /// Text that the element's name contains.
        #[arg(long, value_name = "S")]
        name: Option<String>,
        /// Text that the name of the element's storey contains.
        #[arg(long, value_name = "S")]
        storey: Option<String>,
        /// GlobalId to match exactly; repeatable.
        #[arg(long = "guid", value_name = "G")]
        guids: Vec<String>,
        /// Property that the element has, with this value if one is given. With nothing after the =:
        /// elements that have no value for it.
        #[arg(long, value_name = "[PSET.]NAME[=VALUE]")]
        prop: Option<String>,
        /// Part of the description (see `set_description`).
        #[arg(
            long,
            value_name = "TEXT",
            help = "Part of the description, as set_description writes it."
        )]
        description: Option<String>,
        /// List at most N elements (default: all); the count is still of all of them.
        #[arg(long, value_name = "N", allow_negative_numbers = true)]
        limit: Option<usize>,
        /// Print everything about each element, as show does.
        #[arg(long)]
        details: bool,
        /// Print the result as one JSON document.
        #[arg(long)]
        json: bool,
    },
    /// Show everything about one or more elements: type, tag, bounds and properties.
    Show {
        /// Revit (.rvt, .rfa) or IFC file.
        file: PathBuf,
        /// Element to show (#id, id, GlobalId or eid:ElementId); repeatable.
        #[arg(value_name = "REF", required = true)]
        references: Vec<String>,
        /// Print the elements as one JSON document.
        #[arg(long)]
        json: bool,
    },
    /// Find hard clashes and clearance violations between elements.
    #[command(after_help = CLASH_HELP)]
    Clash {
        /// Revit (.rvt, .rfa) or IFC file.
        file: PathBuf,
        /// Set A: IFC types separated by commas, such as IfcDuctSegment,IfcPipeSegment (default:
        /// every element). A type that matches nothing leaves set A empty.
        #[arg(long, value_name = "TYPES")]
        a: Option<String>,
        /// Set B: IFC types separated by commas, such as IfcBeam. Without it, the elements of set A
        /// are checked against each other.
        #[arg(long, value_name = "TYPES")]
        b: Option<String>,
        /// Leave out clashes that are less than M metres deep (default 0). It does not apply to
        /// --clearance.
        #[arg(long, value_name = "M", value_parser = metres, allow_negative_numbers = true)]
        tolerance: Option<f64>,
        /// Also report elements that do not touch but are closer than M metres.
        #[arg(long, value_name = "M", value_parser = metres, allow_negative_numbers = true)]
        clearance: Option<f64>,
        /// List at most N clashes (default: all); the total is still of all of them.
        #[arg(long, value_name = "N", allow_negative_numbers = true)]
        limit: Option<usize>,
        /// Exit with status 2 when clashes are found, and with status 3 when none is found and
        /// nothing was checked: set A is empty, or --b is given and set B is empty. The report is
        /// printed first either way.
        #[arg(long = "fail-on-clash")]
        fail_on_clash: bool,
        /// Print the clash report as one JSON document.
        #[arg(long)]
        json: bool,
    },
    /// Render a PNG view of the model.
    Render {
        /// Revit (.rvt, .rfa) or IFC file.
        file: PathBuf,
        /// Output PNG path, or - for standard output.
        #[arg(short = 'o', long, value_name = "PNG")]
        output: PathBuf,
        /// View direction: top, front, right or iso (default iso).
        #[arg(long, value_name = "VIEW")]
        view: Option<String>,
        /// Image width in pixels, 1..=4096 (default 800).
        #[arg(long, value_name = "W", allow_negative_numbers = true)]
        width: Option<u32>,
        /// Image height in pixels, 1..=4096 (default 600).
        #[arg(long, value_name = "H", allow_negative_numbers = true)]
        height: Option<u32>,
        /// Element to draw in red, paler where others hide it (#id, id, GlobalId or eid:ElementId);
        /// repeatable.
        #[arg(long = "highlight", value_name = "REF")]
        highlight: Vec<String>,
        /// Element to frame the camera on (#id, id, GlobalId or eid:ElementId); repeatable.
        #[arg(long = "focus", value_name = "REF")]
        focus: Vec<String>,
        /// Two elements that clash: draws the first in red and the second in blue, framed on the
        /// place where they meet. Not with --highlight or --focus.
        #[arg(long = "clash", value_name = "REF", num_args = 2)]
        clash: Vec<String>,
    },
    /// Apply a JSON list of edit operations and write the result as IFC.
    #[command(after_help = EDIT_HELP)]
    Edit {
        /// Revit (.rvt, .rfa) or IFC file.
        file: PathBuf,
        /// JSON file with the list of operations (see below).
        #[arg(long, value_name = "JSON_FILE")]
        ops: PathBuf,
        /// Output IFC path, or - for standard output.
        #[arg(short = 'o', long, value_name = "OUT_IFC")]
        output: PathBuf,
        /// Print the changeset as one JSON document.
        #[arg(long)]
        json: bool,
    },
    /// Convert a Revit or IFC file to an IFC file (plumb never writes Revit files).
    Convert {
        /// Revit (.rvt, .rfa) or IFC file.
        file: PathBuf,
        /// Output IFC path, or - for standard output.
        #[arg(short = 'o', long, value_name = "OUT_IFC")]
        output: PathBuf,
        /// Print the result as one JSON document.
        #[arg(long)]
        json: bool,
    },
    /// Generate a synthetic IFC4 building for tests and benchmarks.
    Gen {
        /// Output IFC path, or - for standard output.
        #[arg(short = 'o', long, value_name = "OUT_IFC")]
        output: PathBuf,
        /// Number of storeys.
        #[arg(long, value_name = "N", allow_negative_numbers = true)]
        storeys: Option<u32>,
        /// Bays along X.
        #[arg(long = "bays-x", value_name = "N", allow_negative_numbers = true)]
        bays_x: Option<u32>,
        /// Bays along Y.
        #[arg(long = "bays-y", value_name = "N", allow_negative_numbers = true)]
        bays_y: Option<u32>,
        /// Grid spacing in metres.
        #[arg(long = "bay-size", value_name = "M", value_parser = metres, allow_negative_numbers = true)]
        bay_size: Option<f64>,
        /// Storey height in metres.
        #[arg(long = "storey-height", value_name = "M", value_parser = metres, allow_negative_numbers = true)]
        storey_height: Option<f64>,
        /// Duct segments per storey.
        #[arg(long, value_name = "N", allow_negative_numbers = true)]
        ducts: Option<u32>,
        /// Do not route any duct through a beam.
        #[arg(long = "no-clash-ducts")]
        no_clash_ducts: bool,
        /// Write coordinates in metres instead of millimetres.
        #[arg(long)]
        metres: bool,
        /// Seed for generated identifiers.
        #[arg(long, value_name = "N")]
        seed: Option<u64>,
        /// Print the generation summary as one JSON document.
        #[arg(long)]
        json: bool,
    },
    /// Serve a model to Claude over MCP (JSON-RPC on stdin and stdout).
    Mcp {
        /// Revit (.rvt, .rfa) or IFC file to serve; without it, Claude opens a file itself.
        file: Option<PathBuf>,
    },
    /// Time the import (Revit files only), parse, index, geometry, clash, render and write stages.
    Bench {
        /// Revit (.rvt, .rfa) or IFC file.
        file: PathBuf,
        /// Repetitions per stage (default 5).
        #[arg(long, value_name = "N", allow_negative_numbers = true)]
        runs: Option<usize>,
        /// Print the timings as one JSON document.
        #[arg(long)]
        json: bool,
    },
}

fn main() -> ExitCode {
    // (v0.4.2) A panic caught by the plumb-rvt guard prints only the `error:` line below.
    plumb_rvt::quiet_guarded_panics();
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(err) => {
            return match err.kind() {
                ErrorKind::DisplayHelp | ErrorKind::DisplayVersion => {
                    let _ = write!(io::stdout(), "{err}");
                    ExitCode::SUCCESS
                }
                ErrorKind::DisplayHelpOnMissingArgumentOrSubcommand => {
                    output::complain("a subcommand is required; run 'plumb --help' for the list");
                    ExitCode::from(1)
                }
                ErrorKind::InvalidSubcommand if first_is_a_file() => {
                    output::complain(
                        "say what to do with the file, for example 'plumb info FILE'; run 'plumb --help' for the list",
                    );
                    ExitCode::from(1)
                }
                _ => {
                    output::complain(&usage_message(&err.to_string()));
                    ExitCode::from(1)
                }
            };
        }
    };
    match run(cli.command) {
        Ok(code) => ExitCode::from(code),
        // A reader that closed stdout (for example `plumb search ... | head`) ends the command
        // quietly with status 0 (contract v0.3.3).
        Err(_) if output::stdout_closed() => ExitCode::SUCCESS,
        Err(err) => {
            output::complain(&format!("{err:#}"));
            ExitCode::from(1)
        }
    }
}

/// Whether the first argument is the name of a file, where a subcommand should be (v0.5.0).
fn first_is_a_file() -> bool {
    std::env::args_os()
        .nth(1)
        .is_some_and(|arg| std::path::Path::new(&arg).is_file())
}

/// The first paragraph of a clap error (without its `error:` prefix and usage lines), on one line.
fn usage_message(rendered: &str) -> String {
    let body = rendered.strip_prefix("error: ").unwrap_or(rendered);
    let paragraph = body.split("\n\n").next().unwrap_or(body);
    paragraph
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Runs a subcommand and returns its exit status.
fn run(command: Command) -> anyhow::Result<u8> {
    match command {
        Command::Info { file, json } => commands::info(&file, json),
        Command::Search {
            file,
            types,
            name,
            storey,
            guids,
            prop,
            limit,
            details,
            description,
            json,
        } => commands::search(
            &file,
            commands::SearchArgs {
                types,
                name,
                storey,
                guids,
                prop,
                limit,
                details,
                description,
            },
            json,
        ),
        Command::Show {
            file,
            references,
            json,
        } => commands::show(&file, &references, json),
        Command::Clash {
            file,
            a,
            b,
            tolerance,
            clearance,
            limit,
            fail_on_clash,
            json,
        } => commands::clash(
            &file,
            commands::ClashArgs {
                a,
                b,
                tolerance,
                clearance,
                limit,
                fail_on_clash,
            },
            json,
        ),
        Command::Render {
            file,
            output,
            view,
            width,
            height,
            highlight,
            focus,
            clash,
        } => commands::render(
            &file,
            &output,
            commands::RenderArgs {
                view,
                width,
                height,
                highlight,
                focus,
                clash,
            },
        ),
        Command::Edit {
            file,
            ops,
            output,
            json,
        } => commands::edit(&file, &ops, &output, json),
        Command::Convert { file, output, json } => commands::convert(&file, &output, json),
        Command::Gen {
            output,
            storeys,
            bays_x,
            bays_y,
            bay_size,
            storey_height,
            ducts,
            no_clash_ducts,
            metres,
            seed,
            json,
        } => commands::gen(
            &output,
            commands::GenArgs {
                storeys,
                bays_x,
                bays_y,
                bay_size,
                storey_height,
                ducts,
                no_clash_ducts,
                metres,
                seed,
            },
            json,
        ),
        Command::Mcp { file } => commands::mcp(file.as_deref()),
        Command::Bench { file, runs, json } => bench::run(&file, runs, json),
    }
}
