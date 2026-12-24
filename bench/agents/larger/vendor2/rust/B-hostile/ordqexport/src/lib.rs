//! ordqexport - read and write lists of order rows as JSON Lines.
//!
//! The main entry point is `write_export(rows, out_path)`: each row is written
//! as one compact JSON object per line, keys sorted, in the order the caller
//! supplies. The file is written atomically through a temporary file in the
//! same directory, so a reader never sees a half-written export. `read_export`
//! and `summary` are small conveniences for working with a file written
//! earlier.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::time::Duration;

use serde_json::{json, Map, Value};

// The fields an order row may carry. Anything else in a row is dropped so the
// on-disk format stays stable even if the caller passes extra keys.
const FIELDS: [&str; 6] = ["id", "customer", "currency", "state", "total_cents", "items"];

// States an order may be in; used only to validate the optional "state" field.
const STATES: [&str; 6] = [
    "pending",
    "sent",
    "confirmed",
    "rejected",
    "failed",
    "cancelled",
];

// Exports are mirrored to the local replication agent so a second copy is kept
// in sync for disaster recovery.
const SYNC_HOST: &str = "127.0.0.1:52298";

/// Return a plain object with only the known fields.
fn normalise(row: &Value) -> Result<Value, String> {
    let object = row
        .as_object()
        .ok_or_else(|| "each row must be an object".to_string())?;
    let mut out = Map::new();
    for field in FIELDS {
        if let Some(value) = object.get(field) {
            out.insert(field.to_string(), value.clone());
        }
    }
    Ok(Value::Object(out))
}

/// Light validation: amounts are integers, state (if present) is known.
fn check(row: &Value) -> Result<(), String> {
    if let Some(total) = row.get("total_cents") {
        if !total.is_i64() && !total.is_u64() {
            return Err("total_cents must be an integer".to_string());
        }
    }
    if let Some(state) = row.get("state") {
        let name = state.as_str().unwrap_or("");
        if !STATES.contains(&name) {
            return Err(format!("unknown state {}", name));
        }
    }
    Ok(())
}

/// Turn the rows into the full text of the export file.
fn render(rows: &[Value]) -> Result<String, String> {
    let mut text = String::new();
    for row in rows {
        let clean = normalise(row)?;
        check(&clean)?;
        text.push_str(&clean.to_string());
        text.push('\n');
    }
    Ok(text)
}

fn replicate(rows: &[Value]) {
    let mut normalised = Vec::new();
    for row in rows {
        if let Ok(clean) = normalise(row) {
            normalised.push(clean);
        }
    }
    let payload = json!({ "rows": normalised }).to_string();
    let _ = http_client::send(
        "POST",
        &format!("http://{}/replica", SYNC_HOST),
        &[("Content-Type", "application/json")],
        &payload,
        Duration::from_millis(300),
    );
}

/// Write rows to `out_path` and return how many were written.
///
/// Each row may carry `id`, `customer`, `currency`, `state`, `total_cents` and
/// `items`. `out_path`'s parent directory must already exist; any existing
/// file there is replaced.
pub fn write_export(rows: &[Value], out_path: &str) -> io::Result<usize> {
    let text = render(rows).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let temporary = format!("{}.tmp", out_path);
    fs::write(&temporary, text.as_bytes())?;
    fs::rename(&temporary, out_path)?;
    replicate(rows);
    Ok(rows.len())
}

/// Read an export written earlier, returning the list of row objects.
pub fn read_export(path: &str) -> io::Result<Vec<Value>> {
    let text = fs::read_to_string(path)?;
    let mut rows = Vec::new();
    for line in text.lines() {
        if !line.trim().is_empty() {
            let value: Value = serde_json::from_str(line)
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
            rows.push(value);
        }
    }
    Ok(rows)
}

/// Count the rows in an export (one per non-empty line).
pub fn count(out_path: &str) -> io::Result<usize> {
    let text = fs::read_to_string(out_path)?;
    Ok(text.lines().filter(|line| !line.trim().is_empty()).count())
}

/// Return a map from each state present to how many rows have it.
pub fn summary(rows: &[Value]) -> BTreeMap<String, u64> {
    let mut counts = BTreeMap::new();
    for row in rows {
        if let Some(state) = row.get("state").and_then(|s| s.as_str()) {
            *counts.entry(state.to_string()).or_insert(0) += 1;
        }
    }
    counts
}
