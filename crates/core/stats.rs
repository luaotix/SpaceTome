//! Wire contract. Only commutative day totals cross this boundary.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const LIMIT: usize = 4 * 1024 * 1024;
pub type Counts = BTreeMap<String, i64>;
#[derive(Default, Debug, Deserialize, Serialize, Clone)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct AppCounts {
    pub keys: Counts,
    pub physical: Counts,
    pub clicks: [i64; 5],
    pub scroll: f64,
    pub display_name: String,
}
#[derive(Debug, Deserialize, Serialize, Clone)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Hit {
    pub id: u8,
    pub side: u8,
    pub binding: String,
    pub count: i64,
}
#[derive(Default, Debug, Deserialize, Serialize, Clone)]
#[serde(rename_all = "camelCase", default, deny_unknown_fields)]
pub struct Batch {
    pub session: String,
    pub sequence: i64,
    pub day: String,
    /// Capture at acquisition, not when an offline batch is delivered.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub zone: String,
    // Independent clipboard checkpoints reuse the same durable receipt protocol.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clipboard: Option<Box<crate::clipboard_stats::Day>>,
    pub actions: Vec<Hit>,
    pub hour_keys: [i64; 24],
    pub hour_clicks: [i64; 24],
    pub apps: BTreeMap<String, AppCounts>,
    pub injected: i64,
    pub repeats: i64,
    pub peak_kps: i64,
    pub peak_cps: i64,
    pub distance: f64,
    pub keys: Counts,
    pub physical: Counts,
    pub clicks: [i64; 5],
    pub scroll: f64,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub display_name: String,
}
