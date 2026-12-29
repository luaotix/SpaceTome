//! The idle path reads one endpoint meter. No recording stream, icon I/O,
//! title lookup or per-session enumeration until a non-zero peak appears.
use super::*;
use space_platform::com::audio::Playback;

const FLOOR: f32 = 0.00001;

pub fn sample(device: &mut Option<Playback>, cfg: &Settings) -> Option<BTreeSet<String>> {
    if !device.as_ref().is_some_and(Playback::is_default) {
        *device = Some(Playback::connect().ok()?);
    }
    let device = device.as_ref()?;
    let mut playing = BTreeSet::new();
    if !device.master.audible(FLOOR)? {
        return Some(playing);
    }

    // A sample now outlives the old session cache. Release session handles
    // immediately, and only resolve processes that actually have signal.
    let mut paths = std::collections::HashMap::new();
    for s in device.audible_sessions(FLOOR).ok()? {
        let app = if s.system {
            "系统声音".to_string()
        } else {
            let path = paths
                .entry(s.pid)
                .or_insert_with(|| space_platform::process::image(s.pid));
            let Some(stem) = path
                .as_ref()
                .and_then(|p| p.file_stem())
                .and_then(|p| p.to_str())
            else {
                continue;
            };
            let Some(app) = name(stem) else { continue };
            app
        };
        if !cfg.exclude.contains(&app) {
            playing.insert(app);
        }
    }
    Some(playing)
}
