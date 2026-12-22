#![forbid(unsafe_code)]
//! plumb-gen: synthetic IFC4 building generator for tests and benchmarks.
//!
//! `generate` writes a complete IFC4 (STEP Part 21) text for a multi-storey building with a
//! column grid, beams, slabs, walls, a door with its opening, and rigid duct segments. The
//! output is deterministic: the same options always give byte-identical text.

mod build;
mod text;

/// Parameters of the generated building.
#[derive(Debug, Clone, PartialEq)]
pub struct GenOptions {
    pub storeys: u32,
    pub bays_x: u32,
    pub bays_y: u32,
    /// Grid spacing in metres.
    pub bay_size: f64,
    /// Storey height in metres.
    pub storey_height: f64,
    pub ducts_per_storey: u32,
    /// Route even-numbered ducts inside the beam depth so they clash.
    pub clash_ducts: bool,
    /// Write coordinates in millimetres (MILLI METRE units) when true.
    pub millimetres: bool,
    pub seed: u64,
}

impl Default for GenOptions {
    /// storeys 3, bays_x 4, bays_y 3, bay_size 6.0, storey_height 3.5, ducts_per_storey 2,
    /// clash_ducts true, millimetres true, seed 1.
    fn default() -> GenOptions {
        GenOptions {
            storeys: 3,
            bays_x: 4,
            bays_y: 3,
            bay_size: 6.0,
            storey_height: 3.5,
            ducts_per_storey: 2,
            clash_ducts: true,
            millimetres: true,
            seed: 1,
        }
    }
}

/// Entity counts of a generated file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GenSummary {
    pub storeys: usize,
    pub columns: usize,
    pub beams: usize,
    pub slabs: usize,
    pub walls: usize,
    pub doors: usize,
    pub ducts: usize,
    pub expected_duct_beam_clashes: usize,
    /// Number of DATA instances written.
    pub entities: usize,
}

/// Generates an IFC4 file text and its summary.
pub fn generate(opts: &GenOptions) -> (String, GenSummary) {
    build::generate(opts)
}
