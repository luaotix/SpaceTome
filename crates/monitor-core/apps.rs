//! Only Counts and Interval are saved. Process IDs live in the authenticated
//! desktop pipe for the duration of an icon lookup.
use crate::book::Pair;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Counts {
    pub name: String,
    pub relay: bool,
    pub bytes: Pair,
}
pub type Totals = BTreeMap<String, Counts>;
#[derive(Default, Clone, Serialize, Deserialize)]
pub struct Interval {
    pub ms: i64,
    pub totals: Totals,
}
impl Interval {
    pub fn merge(&mut self, other: &Self) {
        self.ms += other.ms;
        for (id, v) in &other.totals {
            accumulate(&mut self.totals, id, v, v.bytes)
        }
    }
}

pub fn accumulate(items: &mut Totals, id: &str, v: &Counts, bytes: Pair) {
    if bytes == [0, 0] {
        return;
    }
    if let Some(item) = items.get_mut(id) {
        item.bytes[0] += bytes[0];
        item.bytes[1] += bytes[1];
    } else {
        items.insert(
            id.to_owned(),
            Counts {
                name: v.name.clone(),
                relay: v.relay,
                bytes,
            },
        );
    }
}

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Status {
    #[default]
    Starting,
    Paused,
    Unsupported,
    Unavailable,
    Active,
}

// Dedicated non-process ID ("METATUN1"). Save only a fixed source label,
// never a user's adapter alias, IP address or the active route.
const META_TUNNEL: &str = "4D45544154554E31";

#[derive(Default)]
pub struct Observation {
    pub tunnel: bool,
    pub status: Status,
    pub readable: u32,
    pub missed: u32,
    pub processes: BTreeMap<String, u32>,
    pub delta: Totals,
}

#[derive(Default, Debug, Clone, Serialize, Deserialize)]
pub struct Row {
    pub id: String,
    pub pid: Option<u32>,
    pub totals: Counts,
    pub speed: Option<[f64; 2]>,
}
#[derive(Default, Debug, Clone, Serialize, Deserialize)]
pub struct Network {
    /// Local accounting day, tied to the same snapshot as the live totals.
    #[serde(default)]
    pub day: String,
    pub status: Status,
    pub readable: u32,
    pub missed: u32,
    pub rows: Vec<Row>,
    pub physical: Option<[f64; 2]>,
    /// Milliseconds before the newest sample, upload / download bytes per second.
    #[serde(default)]
    pub trend: Vec<(u32, [f64; 2])>,
    pub ms: i64,
}
impl Observation {
    pub fn meta_tunnel(&mut self, bytes: Pair) {
        if self.status != Status::Active {
            return;
        }
        self.tunnel = true;
        let meta = Counts {
            name: "Meta Tunnel · 虚拟网卡".into(),
            relay: true,
            bytes,
        };
        accumulate(&mut self.delta, META_TUNNEL, &meta, bytes);
    }
    pub fn snapshot(&self, today: &Interval, ms: i64) -> Network {
        let measured = self.status == Status::Active && (150..=10000).contains(&ms);
        let rows = today
            .totals
            .iter()
            .map(|(id, item)| {
                let pid = self.processes.get(id).copied();
                let change = self.delta.get(id);
                Row {
                    id: id.clone(),
                    pid,
                    totals: item.clone(),
                    speed: (measured
                        && (pid.is_some()
                            || change.is_some()
                            || (id == META_TUNNEL && self.tunnel)))
                        .then(|| {
                            change
                                .map_or([0, 0], |v| v.bytes)
                                .map(|x| x as f64 * 1000. / ms as f64)
                        }),
                }
            })
            .collect();
        Network {
            day: String::new(),
            status: self.status,
            readable: self.readable,
            missed: self.missed,
            rows,
            ms: today.ms,
            physical: None,
            trend: Vec::new(),
        }
    }
}
