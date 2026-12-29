//! Persistent app preferences. Keep the path digest and display name only,
// never session PIDs, traffic counters or the full executable path.
use super::*;
use serde::{Deserialize, Serialize};
use std::{io, path::Path};

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct App {
    pub id: String,
    name: String,
    relay: bool,
}

impl App {
    pub fn from_row(row: &Row) -> Self {
        Self {
            id: row.id.clone(),
            name: row.totals.name.clone(),
            relay: row.totals.relay,
        }
    }
}

const FILE: &str = "network-pins.json";

pub(super) fn load(root: &Path) -> io::Result<Vec<App>> {
    read(root, FILE)
}
fn read<T: serde::de::DeserializeOwned + Default>(root: &Path, file: &str) -> io::Result<T> {
    let path = root.join("Config/SpaceKeys").join(file);
    match space_storage::config::read(&path)? {
        Some(data) => Ok(serde_json::from_slice(space_storage::config::json_bytes(
            &data,
        ))?),
        None => Ok(T::default()),
    }
}

pub(super) fn save(root: &Path, old: &[App], next: &[App]) -> io::Result<()> {
    if load(root)? != old {
        return Err(io::Error::other("应用置顶配置已变化"));
    }
    write_config(root, FILE, next)
}
fn write_config<T: Serialize + ?Sized>(root: &Path, name: &str, next: &T) -> io::Result<()> {
    let path = root.join("Config/SpaceKeys").join(name);
    space_storage::config::write(&path, &serde_json::to_vec_pretty(next)?)
}

#[derive(Default, Serialize, Deserialize)]
struct Options {
    refresh_ms: u64,
}
const OPTIONS: &str = "network-view.json";
pub(super) fn interval(root: &Path) -> Option<u64> {
    let ms = read::<Options>(root, OPTIONS).ok()?.refresh_ms;
    INTERVALS.contains(&ms).then_some(ms)
}
pub(super) fn set_interval(root: &Path, old: u64, ms: u64) -> bool {
    INTERVALS.contains(&ms)
        && interval(root) == Some(old)
        && write_config(root, OPTIONS, &Options { refresh_ms: ms }).is_ok()
}
impl View {
    pub(super) fn move_pin(&mut self, id: &str, slot: usize) {
        let Some(target) = self.visible().nth(slot).map(|r| r.id.clone()) else {
            return;
        };
        let mut next = self.app_pins.clone();
        let index = |key: &str| next.iter().position(|p| p.id == key);
        if let (Some(a), Some(b)) = (index(id), index(&target)) {
            if a != b {
                let app = next.remove(a);
                next.insert(b, app);
                self.save_pins(next, false);
            }
        }
    }
    pub(super) fn load_pins(&mut self, root: std::path::PathBuf) {
        self.pin_root = root;
        self.refresh_ms = interval(&self.pin_root).unwrap_or(0);
        match load(&self.pin_root) {
            Ok(pins) => self.app_pins = pins,
            Err(_) => self.pin_error = Some("置顶读取失败"),
        }
        self.reorder();
    }
    pub(super) fn toggle_app(&mut self, slot: usize) {
        let Some(app) = self.visible().nth(slot).map(App::from_row) else {
            return;
        };
        let mut next = self.app_pins.clone();
        if let Some(pos) = next.iter().position(|a| a.id == app.id) {
            next.remove(pos);
        } else {
            next.insert(0, app);
        }
        self.save_pins(next, true)
    }
    fn save_pins(&mut self, next: Vec<App>, reset: bool) {
        if self.pin_root.as_os_str().is_empty()
            || save(&self.pin_root, &self.app_pins, &next).is_err()
        {
            self.pin_error = Some("置顶保存失败");
            return;
        }
        self.pin_error = None;
        self.app_pins = next;
        if reset {
            self.page = 0;
        }
        self.reorder();
    }
    pub(super) fn arrange_pins(&mut self) {
        self.top_rows.clear();
        if self.app_pins.is_empty() || self.history.message(self.tab).is_some() {
            return;
        }
        let rows = self.history.rows(&self.data, self.tab);
        let by_id: HashMap<_, _> = rows.iter().map(|r| (r.id.as_str(), r)).collect();
        let pinned: std::collections::HashSet<_> =
            self.app_pins.iter().map(|p| p.id.as_str()).collect();
        self.order
            .retain(|&i| !pinned.contains(rows[i].id.as_str()));
        for pin in &self.app_pins {
            let live = by_id.get(pin.id.as_str()).copied();
            if live.map_or(pin.relay, |r| r.totals.relay) != (self.tab == 2) {
                continue;
            }
            self.top_rows.push(live.cloned().unwrap_or_else(|| Row {
                id: pin.id.clone(),
                totals: space_monitor_core::apps::Counts {
                    name: pin.name.clone(),
                    relay: pin.relay,
                    ..Default::default()
                },
                ..Default::default()
            }));
        }
    }
}
