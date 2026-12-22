//! Metres in JSON (v0.5.0). They are rounded to a micrometre, so that `0.3` is not written as
//! `0.2999999999999998`: that costs a reader attention and an assistant tokens, and it differs
//! between two exports of the same building. The Rust values stay exact.

use crate::{Aabb, Material, StoreyInfo};
use serde::{Serialize, Serializer};

/// `metres` rounded to a micrometre, never `-0`.
pub(crate) fn micrometres(metres: f64) -> f64 {
    let rounded = (metres * 1e6).round() / 1e6;
    if rounded.is_finite() {
        rounded + 0.0
    } else {
        metres
    }
}

/// `bounds` with rounded corners.
pub(crate) fn aabb(bounds: Aabb) -> Aabb {
    Aabb {
        min: bounds.min.map(micrometres),
        max: bounds.max.map(micrometres),
    }
}

pub(crate) fn metres<S: Serializer>(value: &f64, out: S) -> Result<S::Ok, S::Error> {
    micrometres(*value).serialize(out)
}

pub(crate) fn maybe<S: Serializer>(value: &Option<f64>, out: S) -> Result<S::Ok, S::Error> {
    value.map(micrometres).serialize(out)
}

pub(crate) fn point<S: Serializer>(value: &[f64; 3], out: S) -> Result<S::Ok, S::Error> {
    value.map(micrometres).serialize(out)
}

pub(crate) fn bounds<S: Serializer>(value: &Option<Aabb>, out: S) -> Result<S::Ok, S::Error> {
    value.map(aabb).serialize(out)
}

pub(crate) fn storeys<S: Serializer>(value: &[StoreyInfo], out: S) -> Result<S::Ok, S::Error> {
    out.collect_seq(value.iter().map(|storey| StoreyInfo {
        elevation: storey.elevation.map(micrometres),
        ..storey.clone()
    }))
}

pub(crate) fn materials<S: Serializer>(value: &[Material], out: S) -> Result<S::Ok, S::Error> {
    out.collect_seq(value.iter().map(|material| Material {
        thickness: material.thickness.map(micrometres),
        ..material.clone()
    }))
}

#[cfg(test)]
mod tests {
    use super::micrometres;

    #[test]
    fn metres_are_rounded_to_a_micrometre() {
        for (exact, written) in [
            (0.299_999_999_999_999_8, 0.3),
            (24.400_000_000_000_002, 24.4),
            (-0.000_000_4, 0.0),
            (-0.000_000_6, -0.000_001),
            (12_345_678.123_456_78, 12_345_678.123_457),
            (0.0, 0.0),
            (1e300, 1e300),
        ] {
            let got = micrometres(exact);
            assert_eq!(got, written, "{exact}");
            assert!(got != 0.0 || got.is_sign_positive(), "{exact}");
        }
        assert!(micrometres(f64::NAN).is_nan());
        assert_eq!(micrometres(1e305), 1e305);
        assert_eq!(micrometres(f64::INFINITY), f64::INFINITY);
    }
}
