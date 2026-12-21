#![forbid(unsafe_code)]
//! The `plumb` command-line binary: inspect, search, clash-check, render, edit, convert, generate
//! and serve Revit and IFC models. Contract: docs/ARCHITECTURE.md, section "plumb-cli: the `plumb` binary".
//!
//! Every failure prints `error: <message>` on stderr and exits with status 1. The only other
//! non-zero status is 2, used by `clash --fail-on-clash` after the report has been printed.

mod bench;
mod commands;
mod output;

use std::io::{self, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use clap::error::ErrorKind;
use clap::{Parser, Subcommand};

/// Command-line interface of `plumb`.
#[derive(Debug, Parser)]
#[command(
    name = "plumb",
    version,
    about = "Inspect, search, clash-check, render, edit and convert Revit and IFC building models"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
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
    Search {
        /// Revit (.rvt, .rfa) or IFC file.
        file: PathBuf,
        /// Canonical IFC type name, e.g. IfcWall; repeatable.
        #[arg(long = "type", value_name = "T")]
        types: Vec<String>,
        /// Element name filter.
        #[arg(long, value_name = "S")]
        name: Option<String>,
        /// Storey name filter.
        #[arg(long, value_name = "S")]
        storey: Option<String>,
        /// GlobalId to match exactly; repeatable.
        #[arg(long = "guid", value_name = "G")]
        guids: Vec<String>,
        /// Property filter: [PSET.]NAME[=VALUE].
        #[arg(long, value_name = "[PSET.]NAME[=VALUE]")]
        prop: Option<String>,
        /// Maximum number of elements returned.
        #[arg(long, value_name = "N")]
        limit: Option<usize>,
        /// Print the result as one JSON document.
        #[arg(long)]
        json: bool,
    },
    /// Find hard clashes and clearance violations between elements.
    Clash {
        /// Revit (.rvt, .rfa) or IFC file.
        file: PathBuf,
        /// Comma-separated types for set A (default: every element).
        #[arg(long, value_name = "TYPES")]
        a: Option<String>,
        /// Comma-separated types for set B (default: single-set test on A).
        #[arg(long, value_name = "TYPES")]
        b: Option<String>,
        /// Tolerance in metres.
        #[arg(long, value_name = "M")]
        tolerance: Option<f64>,
        /// Clearance distance in metres.
        #[arg(long, value_name = "M")]
        clearance: Option<f64>,
        /// Maximum number of clashes reported.
        #[arg(long, value_name = "N")]
        limit: Option<usize>,
        /// Exit with status 2 when at least one clash is found.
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
        /// Output PNG path.
        #[arg(short = 'o', long, value_name = "PNG")]
        output: PathBuf,
        /// View direction: top, front, right or iso (default iso).
        #[arg(long, value_name = "VIEW")]
        view: Option<String>,
        /// Image width in pixels, 1..=4096 (default 800).
        #[arg(long, value_name = "W")]
        width: Option<u32>,
        /// Image height in pixels, 1..=4096 (default 600).
        #[arg(long, value_name = "H")]
        height: Option<u32>,
        /// Element to highlight (#id, id, GlobalId or eid:ElementId); repeatable.
        #[arg(long = "highlight", value_name = "REF")]
        highlight: Vec<String>,
        /// Element to frame the camera on (#id, id, GlobalId or eid:ElementId); repeatable.
        #[arg(long = "focus", value_name = "REF")]
        focus: Vec<String>,
    },
    /// Apply a JSON list of edit operations and write the result as IFC.
    Edit {
        /// Revit (.rvt, .rfa) or IFC file.
        file: PathBuf,
        /// JSON file holding an array of edit operations.
        #[arg(long, value_name = "JSON_FILE")]
        ops: PathBuf,
        /// Output IFC path.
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
        /// Output IFC path.
        #[arg(short = 'o', long, value_name = "OUT_IFC")]
        output: PathBuf,
        /// Print the result as one JSON document.
        #[arg(long)]
        json: bool,
    },
    /// Generate a synthetic IFC4 building for tests and benchmarks.
    Gen {
        /// Output IFC path.
        #[arg(short = 'o', long, value_name = "OUT_IFC")]
        output: PathBuf,
        /// Number of storeys.
        #[arg(long, value_name = "N")]
        storeys: Option<u32>,
        /// Bays along X.
        #[arg(long = "bays-x", value_name = "N")]
        bays_x: Option<u32>,
        /// Bays along Y.
        #[arg(long = "bays-y", value_name = "N")]
        bays_y: Option<u32>,
        /// Grid spacing in metres.
        #[arg(long = "bay-size", value_name = "M")]
        bay_size: Option<f64>,
        /// Storey height in metres.
        #[arg(long = "storey-height", value_name = "M")]
        storey_height: Option<f64>,
        /// Duct segments per storey.
        #[arg(long, value_name = "N")]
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
    /// Serve the model to Claude over MCP (JSON-RPC on stdin and stdout).
    Mcp {
        /// Revit (.rvt, .rfa) or IFC file to serve.
        file: PathBuf,
    },
    /// Time the import (Revit files only), parse, index, geometry, clash, render and write stages.
    Bench {
        /// Revit (.rvt, .rfa) or IFC file.
        file: PathBuf,
        /// Repetitions per stage (default 5).
        #[arg(long, value_name = "N")]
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
                    eprintln!("error: a subcommand is required; run 'plumb --help' for the list");
                    ExitCode::from(1)
                }
                _ => {
                    eprintln!("error: {}", usage_message(&err.to_string()));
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
            eprintln!("error: {err:#}");
            ExitCode::from(1)
        }
    }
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
            },
            json,
        ),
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
        } => commands::render(
            &file,
            &output,
            commands::RenderArgs {
                view,
                width,
                height,
                highlight,
                focus,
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
        Command::Mcp { file } => commands::mcp(&file),
        Command::Bench { file, runs, json } => bench::run(&file, runs, json),
    }
}
