//! Shared helpers: entity and argument access, numeric checks, the nesting budget.

use crate::{GeomError, GeomOptions};
use plumb_math::{Mesh, Vec3};
use plumb_step::{Entity, EntityId, NumberTable, StepFile, Value};
use std::borrow::Cow;

/// Maximum nesting of items, profiles and derived profiles, and the placement chain length.
pub(crate) const MAX_DEPTH: u32 = 64;

/// Upper bound on the number of nested evaluations for one top-level call. Keeps
/// pathological shared-reference graphs from exploding.
const BUDGET: u64 = 1_000_000;

/// Upper bound on the sides of a circle, ellipse or sweep (the contract does not
/// specify one; this keeps malformed options from exhausting memory).
const MAX_SEGMENTS: u32 = 1024;

/// Upper bound on the points copied into composite curves for one top-level call.
const POINT_BUDGET: u64 = 1 << 24;

/// Recursion state for one top-level geometry call.
pub(crate) struct State {
    depth: u32,
    budget: u64,
    points: u64,
}

impl State {
    pub(crate) fn new() -> State {
        State {
            depth: 0,
            budget: BUDGET,
            points: POINT_BUDGET,
        }
    }

    /// Charges one curve evaluation against the budget.
    pub(crate) fn charge(&mut self, owner: EntityId) -> Result<(), GeomError> {
        if self.budget == 0 {
            return Err(invalid(owner, "geometry nesting too deep or too large"));
        }
        self.budget -= 1;
        Ok(())
    }

    /// Charges `n` curve points copied into a composite against the point budget.
    pub(crate) fn charge_points(&mut self, owner: EntityId, n: usize) -> Result<(), GeomError> {
        match self.points.checked_sub(n as u64) {
            Some(left) => {
                self.points = left;
                Ok(())
            }
            None => Err(invalid(owner, "composite curve too large")),
        }
    }

    /// Runs `f` one nesting level deeper, charging one unit of budget for `owner`.
    pub(crate) fn nested<T>(
        &mut self,
        owner: EntityId,
        f: impl FnOnce(&mut State) -> Result<T, GeomError>,
    ) -> Result<T, GeomError> {
        if self.depth >= MAX_DEPTH || self.budget == 0 {
            return Err(invalid(owner, "geometry nesting too deep or too large"));
        }
        self.depth += 1;
        self.budget -= 1;
        let result = f(self);
        self.depth -= 1;
        result
    }
}

/// Number of sides for circles, ellipses and sweeps.
pub(crate) fn seg_count(opts: &GeomOptions) -> usize {
    opts.circle_segments.clamp(3, MAX_SEGMENTS) as usize
}

/// Number of points for a full circle or ellipse, and the base of arc sample counts.
pub(crate) fn curve_segments(opts: &GeomOptions) -> usize {
    opts.circle_segments.min(MAX_SEGMENTS) as usize
}

pub(crate) fn invalid(owner: EntityId, msg: &str) -> GeomError {
    GeomError::Invalid(owner, msg.to_string())
}

pub(crate) fn ent(file: &StepFile, id: EntityId) -> Result<&Entity, GeomError> {
    file.get(id).ok_or(GeomError::Missing(id))
}

/// True when the argument is absent or `$` / `*`.
pub(crate) fn is_absent(v: Option<&Value>) -> bool {
    match v {
        None => true,
        Some(x) => x.is_null(),
    }
}

/// The entity a reference argument points to.
pub(crate) fn target<'a>(
    file: &'a StepFile,
    owner: EntityId,
    v: Option<&Value>,
    what: &str,
) -> Result<&'a Entity, GeomError> {
    match v.and_then(Value::as_ref_id) {
        Some(id) => ent(file, id),
        None => Err(invalid(owner, &format!("{what} must be a reference"))),
    }
}

/// A finite number argument.
pub(crate) fn num(owner: EntityId, v: Option<&Value>, what: &str) -> Result<f64, GeomError> {
    v.and_then(Value::as_f64)
        .filter(|x| x.is_finite())
        .ok_or_else(|| invalid(owner, &format!("{what} is not a finite number")))
}

/// An optional finite number argument (`$` gives None).
pub(crate) fn opt_num(
    owner: EntityId,
    v: Option<&Value>,
    what: &str,
) -> Result<Option<f64>, GeomError> {
    if is_absent(v) {
        Ok(None)
    } else {
        num(owner, v, what).map(Some)
    }
}

/// A length argument in metres: the file value times `scale`.
pub(crate) fn length(
    owner: EntityId,
    v: Option<&Value>,
    what: &str,
    scale: f64,
) -> Result<f64, GeomError> {
    let x = num(owner, v, what)? * scale;
    if x.is_finite() {
        Ok(x)
    } else {
        Err(invalid(owner, &format!("{what} overflows")))
    }
}

/// A length argument that must not be negative.
pub(crate) fn nonneg_length(
    owner: EntityId,
    v: Option<&Value>,
    what: &str,
    scale: f64,
) -> Result<f64, GeomError> {
    let x = length(owner, v, what, scale)?;
    if x < 0.0 {
        Err(invalid(owner, &format!("{what} is negative")))
    } else {
        Ok(x)
    }
}

/// One row of a list: the items of a `List`, or the numbers of a row of a `Table` (v0.5.0).
/// Table numbers become `Value`s on the spot, so reading a table row allocates nothing.
#[derive(Clone, Copy)]
pub(crate) enum Row<'a> {
    Items(&'a [Value]),
    Reals(&'a [f64]),
    Integers(&'a [i32]),
}

impl<'a> Row<'a> {
    pub(crate) fn len(self) -> usize {
        match self {
            Row::Items(x) => x.len(),
            Row::Reals(x) => x.len(),
            Row::Integers(x) => x.len(),
        }
    }

    /// Item `k`, for `k < len()`.
    pub(crate) fn get(self, k: usize) -> Cow<'a, Value> {
        match self {
            Row::Items(x) => Cow::Borrowed(&x[k]),
            Row::Reals(x) => Cow::Owned(Value::Real(x[k])),
            Row::Integers(x) => Cow::Owned(Value::Integer(i64::from(x[k]))),
        }
    }
}

/// The rows of a list of rows: the items of a `List`, or a `Table` (v0.5.0), which is read row
/// by row without building its rows.
#[derive(Clone, Copy)]
pub(crate) enum Rows<'a> {
    Items(&'a [Value]),
    Table(&'a NumberTable),
}

impl<'a> Rows<'a> {
    /// The rows of the list argument `v`, or the error of a missing or non-list argument.
    pub(crate) fn of(
        owner: EntityId,
        v: Option<&'a Value>,
        what: &str,
    ) -> Result<Rows<'a>, GeomError> {
        if let Some(table) = v.and_then(Value::as_table) {
            return Ok(Rows::Table(table));
        }
        v.and_then(Value::as_list)
            .map(Rows::Items)
            .ok_or_else(|| invalid(owner, &format!("{what} must be a list")))
    }

    pub(crate) fn len(self) -> usize {
        match self {
            Rows::Items(x) => x.len(),
            Rows::Table(table) => table.len(),
        }
    }

    /// Row `k`, for `k < len()`; `None` if that item is not a list.
    pub(crate) fn row(self, k: usize) -> Option<Row<'a>> {
        match self {
            Rows::Items(x) => x[k].as_list().map(Row::Items),
            Rows::Table(table) => {
                let width = table.width();
                let span = k * width..(k + 1) * width;
                table
                    .reals()
                    .map(|x| Row::Reals(&x[span.clone()]))
                    .or_else(|| table.integers().map(|x| Row::Integers(&x[span])))
            }
        }
    }
}

/// A list argument, as its items. A `Table` gives the list of its rows, which is only read
/// for a malformed argument: it fails with the same error as that list.
pub(crate) fn list<'a>(
    owner: EntityId,
    v: Option<&'a Value>,
    what: &str,
) -> Result<Cow<'a, [Value]>, GeomError> {
    match v {
        Some(Value::List(items)) => Ok(Cow::Borrowed(items)),
        Some(Value::Table(table)) => Ok(Cow::Owned(table.to_rows())),
        _ => Err(invalid(owner, &format!("{what} must be a list"))),
    }
}

/// The coordinates of a coordinate list (`CoordList`) in metres, one per row. A row that is not
/// a list fails with `row_error`.
pub(crate) fn coord_list(
    owner: EntityId,
    v: Option<&Value>,
    scale: f64,
    row_error: &str,
) -> Result<Vec<Vec3>, GeomError> {
    let rows = Rows::of(owner, v, "CoordList")?;
    let mut out = Vec::with_capacity(rows.len());
    for k in 0..rows.len() {
        let row = rows.row(k).ok_or_else(|| invalid(owner, row_error))?;
        out.push(coords3(owner, row, scale)?);
    }
    Ok(out)
}

/// A 2D or 3D coordinate tuple (missing z is 0), each value multiplied by `scale`.
pub(crate) fn coords3(owner: EntityId, vals: Row<'_>, scale: f64) -> Result<Vec3, GeomError> {
    let n = vals.len();
    if n != 2 && n != 3 {
        return Err(invalid(owner, "coordinate tuple must have 2 or 3 values"));
    }
    let mut out = [0.0; 3];
    for (k, slot) in out.iter_mut().enumerate().take(n) {
        let x = vals
            .get(k)
            .as_f64()
            .filter(|x| x.is_finite())
            .ok_or_else(|| invalid(owner, "coordinate is not a finite number"))?
            * scale;
        if !x.is_finite() {
            return Err(invalid(owner, "coordinate overflows"));
        }
        *slot = x;
    }
    Ok(out)
}

/// Coordinates of an IFCCARTESIANPOINT or IFCDIRECTION reference, or None for `$`.
pub(crate) fn opt_coords(
    file: &StepFile,
    owner: EntityId,
    v: Option<&Value>,
    scale: f64,
    what: &str,
) -> Result<Option<Vec3>, GeomError> {
    if is_absent(v) {
        return Ok(None);
    }
    let e = target(file, owner, v, what)?;
    let row = list(owner, e.arg(0), what)?;
    coords3(owner, Row::Items(&row[..]), scale).map(Some)
}

/// Coordinates of a required IFCCARTESIANPOINT reference.
pub(crate) fn coords(
    file: &StepFile,
    owner: EntityId,
    v: Option<&Value>,
    scale: f64,
    what: &str,
) -> Result<Vec3, GeomError> {
    opt_coords(file, owner, v, scale, what)?
        .ok_or_else(|| invalid(owner, &format!("{what} is missing")))
}

/// Appends `other` to `mesh`, failing instead of overflowing the u32 vertex indices.
pub(crate) fn append_mesh(mesh: &mut Mesh, owner: EntityId, other: &Mesh) -> Result<(), GeomError> {
    if mesh.positions.len() + other.positions.len() > u32::MAX as usize {
        return Err(invalid(owner, "mesh too large"));
    }
    mesh.append(other);
    Ok(())
}
