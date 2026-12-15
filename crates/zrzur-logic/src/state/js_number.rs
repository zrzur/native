//! JavaScript numbers in store JSON: whole numbers are written without a
//! fraction (`20`, not `20.0`), as `JSON.stringify` does, so a store value
//! compares equal to the web's JSON (`serde_json::Value` tells 20 and 20.0
//! apart). Use with `#[serde(serialize_with = "js_number::ser")]`.

use serde::Serializer;

/// Serialises an `f64` like `JSON.stringify` (NaN/Infinity become null).
pub fn ser<S: Serializer>(n: &f64, s: S) -> Result<S::Ok, S::Error> {
    if !n.is_finite() {
        s.serialize_none()
    } else if n.fract() == 0.0 && n.abs() < 9_007_199_254_740_992.0 {
        s.serialize_i64(*n as i64)
    } else {
        s.serialize_f64(*n)
    }
}

/// The same for an `Option<f64>` field.
pub fn ser_opt<S: Serializer>(n: &Option<f64>, s: S) -> Result<S::Ok, S::Error> {
    match n {
        Some(n) => ser(n, s),
        None => s.serialize_none(),
    }
}
