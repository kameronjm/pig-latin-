//! Output and argument-parsing helpers shared by the subcommands.

use std::io::{self, Write};

use anyhow::{bail, Result};
use plumb_core::{Aabb, ElementRow, PropertyFilter};

/// Writes `value` as one compact JSON document followed by a newline on stdout.
pub fn print_json<T: serde::Serialize>(value: &T) -> Result<()> {
    let text = serde_json::to_string(value)?;
    let mut out = io::stdout().lock();
    writeln!(out, "{text}")?;
    out.flush()?;
    Ok(())
}

/// Splits a comma-separated type list, trimming blanks and dropping empty entries.
pub fn split_types(list: &str) -> Vec<String> {
    list.split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Parses `[PSET.]NAME[=VALUE]`: the value starts after the first `=`, and the pset ends at the
/// first `.` of the part before the `=`.
pub fn parse_prop(spec: &str) -> Result<PropertyFilter> {
    let (left, value) = match spec.split_once('=') {
        Some((left, value)) => (left, Some(value.to_owned())),
        None => (spec, None),
    };
    let (pset, name) = match left.split_once('.') {
        Some((pset, name)) => {
            if pset.is_empty() {
                bail!("invalid --prop '{spec}': empty property set name before '.'");
            }
            (Some(pset.to_owned()), name)
        }
        None => (None, left),
    };
    if name.is_empty() {
        bail!("invalid --prop '{spec}': empty property name");
    }
    Ok(PropertyFilter {
        pset,
        name: name.to_owned(),
        value,
    })
}

/// Checks that a number is finite and not negative.
pub fn check_non_negative(flag: &str, value: f64) -> Result<f64> {
    if !value.is_finite() || value < 0.0 {
        bail!("{flag} must be a finite number >= 0, got {value}");
    }
    Ok(value)
}

/// One-line human form of an element row.
pub fn describe_row(row: &ElementRow) -> String {
    format!(
        "#{} {} {} name={} storey={}",
        row.id,
        row.ifc_type,
        row.global_id,
        row.name.as_deref().unwrap_or("-"),
        row.storey.as_deref().unwrap_or("-"),
    )
}

/// Human form of an optional AABB: `min (x, y, z) max (x, y, z)` in metres, or `none`.
pub fn describe_bounds(bounds: Option<Aabb>) -> String {
    match bounds {
        Some(b) => format!(
            "min ({:.3}, {:.3}, {:.3}) max ({:.3}, {:.3}, {:.3})",
            b.min[0], b.min[1], b.min[2], b.max[0], b.max[1], b.max[2]
        ),
        None => "none".to_owned(),
    }
}
