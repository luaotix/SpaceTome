//! A split keyboard is enabled only by a local configuration file.
//! Keep geometry and captions in local settings. No script, paths or commands.
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs,
    io::{self, Read},
    path::Path,
};

const LIMIT: usize = 64 * 1024;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    format: String,
    name: String,
    brand: String,
    model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fittings: Option<Fittings>,
    #[serde(default)]
    media: Vec<(String, String)>,
    notes: Vec<(String, String)>,
    keys: Vec<Key>,
    // Never serialize a local history policy as part of a portable layout.
    #[serde(skip)]
    pub allocation: Option<Allocation>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct History {
    format: String,
    layout: serde_json::Value,
    // Provenance only. Daily aggregates can contain both kinds of records.
    changed_at: String,
    allocation: Allocation,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Allocation {
    weights: Vec<(String, u32)>,
    unassigned: String,
    #[serde(default)]
    former_keys: Vec<String>,
}

fn history(bytes: &[u8]) -> io::Result<Profile> {
    if bytes.len() > 2 * LIMIT {
        return Err(invalid());
    }
    let h: History =
        serde_json::from_slice(crate::config::json_bytes(bytes)).map_err(|_| invalid())?;
    let mut layout = parse(&serde_json::to_vec(&h.layout).map_err(|_| invalid())?)?;
    let valid = |id: &str| {
        matches!(id, "BackspaceUpper" | "BackspaceLeft" | "BackspaceRightB")
            && layout.keys.iter().any(|key| key.id == id)
    };
    let a = &h.allocation;
    let mut seen = HashSet::new();
    if h.format != "SpaceKeys.History.1"
        || h.changed_at.trim().is_empty()
        || !text(&h.changed_at, 64)
        || !valid(&a.unassigned)
        || a.weights.is_empty()
        || a.weights.len() > 3
        || a.weights
            .iter()
            .any(|(id, n)| !valid(id) || !seen.insert(id) || !(1..=1_000_000).contains(n))
        || a.former_keys.len() > 160
        || a.former_keys.iter().any(|id| {
            id.is_empty()
                || id.len() > 32
                || !id.bytes().all(|b| b.is_ascii_graphic())
                || layout.keys.iter().any(|k| k.id == *id)
                || !seen.insert(id)
        })
    {
        return Err(invalid());
    }
    layout.allocation = Some(h.allocation);
    Ok(layout)
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Fittings {
    knob: (f64, f64, f64),
    plate: (f64, f64, f64),
    stick: (f64, f64, f64),
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Key {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    finger: Option<String>,
    id: String,
    label: String,
    row: u8,
    rows: u8,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    physical: String,
    side: String,
}

fn invalid() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        "无法识别键盘配列，请核对格式和键位。",
    )
}

fn text(value: &str, max: usize) -> bool {
    value.chars().count() <= max && !value.chars().any(char::is_control)
}

fn parse(bytes: &[u8]) -> io::Result<Profile> {
    if bytes.len() > LIMIT {
        return Err(invalid());
    }
    let board: Profile =
        serde_json::from_slice(crate::config::json_bytes(bytes)).map_err(|_| invalid())?;
    let mut ids = HashSet::new();
    if board.format != "SpaceKeys.Split.1"
        || !text(&board.name, 24)
        || board.name.trim().is_empty()
        || !text(&board.brand, 12)
        || !text(&board.model, 12)
        || board.notes.len() > 8
        || !board.notes.iter().all(|(k, v)| text(k, 20) && text(v, 256))
        || !(20..=160).contains(&board.keys.len())
    {
        return Err(invalid());
    }
    for k in &board.keys {
        if !text(&k.id, 32)
            || k.id.trim().is_empty()
            || !k.id.bytes().all(|c| c.is_ascii_graphic())
            || k.id.starts_with('_')
            || matches!(k.id.as_str(), "constructor" | "prototype")
            || !ids.insert(k.id.as_str())
            || !matches!(
                k.finger.as_deref(),
                None | Some("LP" | "LR" | "LM" | "LI" | "LT" | "RP" | "RR" | "RM" | "RI" | "RT")
            )
            || !text(&k.label, 20)
            || !text(&k.physical, 72)
            || !text(&k.side, 16)
            || k.row > 5
            || !(1..=2).contains(&k.rows)
            || k.x < 0.
            || k.y < 0.
            || k.width < 16.
            || k.height < 16.
            || k.x + k.width > 2048.
            || k.y + k.height > 412.
        {
            return Err(invalid());
        }
    }
    if !["Space", "F13"].iter().all(|k| ids.contains(*k)) {
        return Err(invalid());
    }
    if let Some(pieces) = &board.fittings {
        for (x, y, width) in [pieces.knob, pieces.plate, pieces.stick] {
            if x < 0. || y < 0. || width < 8. || x + width > 2048. || y + width > 412. {
                return Err(invalid());
            }
        }
    }
    let (mut sources, mut arrows) = (HashSet::new(), HashSet::new());
    for (source, arrow) in &board.media {
        if !matches!(source.as_str(), "PlayPause" | "NextTrack")
            || !matches!(arrow.as_str(), "Left" | "Right" | "Up" | "Down")
            || !ids.contains("Fn2Tap")
            || !ids.contains(arrow.as_str())
            || !sources.insert(source)
            || !arrows.insert(arrow)
        {
            return Err(invalid());
        }
    }
    Ok(board)
}

pub fn load(directory: &Path) -> io::Result<Option<Profile>> {
    let selected = match crate::config::read(&directory.join("keyboard.json"))? {
        Some(raw) if raw == b"null" => return Ok(None),
        Some(raw) => Some(parse(&raw)?),
        None => None,
    };
    if !directory.ends_with("Config/SpaceKeys") {
        return Ok(selected);
    }
    let root = directory
        .parent()
        .and_then(Path::parent)
        .ok_or_else(invalid)?;
    let Some(bytes) = crate::config::read(&root.join("Private/keyboard-history.json"))? else {
        return Ok(selected);
    };
    // A different explicitly selected layout must not inherit someone else's rules.
    let local = match history(&bytes) {
        Ok(local) => local,
        Err(_) if selected.is_some() => return Ok(selected),
        Err(e) => return Err(e),
    };
    if let Some(board) = &selected {
        if serde_json::to_value(board)? != serde_json::to_value(&local)? {
            return Ok(selected);
        }
    }
    Ok(Some(local))
}

pub fn select(directory: &Path, source: Option<&Path>) -> io::Result<()> {
    let target = directory.join("keyboard.json");
    let old = crate::config::read(&target)?;
    let value = match source {
        None => b"null".to_vec(),
        Some(path) => {
            crate::check_file(path)?;
            let mut data = Vec::new();
            fs::File::open(path)?
                .take(LIMIT as u64 + 1)
                .read_to_end(&mut data)?;
            serde_json::to_vec(&parse(&data)?).map_err(|_| invalid())?
        }
    };
    if value.len() > LIMIT {
        return Err(invalid());
    }
    crate::config::write_checked(&target, &value, old.as_deref())
}

#[cfg(test)]
#[test]
fn explicit_profile_only_and_no_partial_import() -> io::Result<()> {
    use serde_json::json;
    let root = std::env::current_exe()?
        .parent()
        .unwrap()
        .join(space_platform::random_id().unwrap());
    let directory = root.join("Config/SpaceKeys");
    fs::create_dir_all(&directory)?;
    let result = (|| {
        assert!(load(&directory)?.is_none());
        let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/examples/alice.json");
        select(&directory, Some(&example))?;
        assert!(load(&directory)?.is_some());
        let old = crate::config::read(&directory.join("keyboard.json"))?;
        let mut raw: serde_json::Value = serde_json::from_slice(&fs::read(&example)?)?;
        let bad = root.join("invalid.json");
        for mut value in [json!({}), json!({"script":"bad"}), raw.clone(), raw.clone()]
            .into_iter()
            .enumerate()
        {
            if value.0 == 2 {
                value.1["keys"][0]["id"] = json!("Space");
            }
            if value.0 == 3 {
                value.1["keys"][0]["x"] = json!(-1);
            }
            fs::write(&bad, value.1.to_string())?;
            assert!(select(&directory, Some(&bad)).is_err());
        }
        for (path, value) in [
            ("/keys/0/finger", json!("other")),
            ("/media/0/1", json!("\\bad")),
            ("/media/1/0", json!("PlayPause")),
            ("/fittings/knob/0", json!(-10)),
        ] {
            let mut malformed = raw.clone();
            if path.ends_with("/finger") {
                malformed["keys"][0]["finger"] = value;
            } else {
                *malformed.pointer_mut(path).unwrap() = value;
            }
            fs::write(&bad, malformed.to_string())?;
            assert!(select(&directory, Some(&bad)).is_err());
        }
        {
            let local = root.join("Private/keyboard-history.json");
            fs::create_dir_all(local.parent().unwrap())?;
            let rule = json!({
                "format":"SpaceKeys.History.1","changedAt":"fixture","layout":raw,
                "allocation":{"weights":[["BackspaceUpper",2],["BackspaceRightB",3]],
                              "unassigned":"BackspaceRightB","formerKeys":["Apps"]}
            });
            for bad in [
                json!([]),
                json!([["BackspaceLeft", 0]]),
                json!([["BackspaceUpper", 1], ["BackspaceUpper", 2]]),
                json!([["Tab", 2]]),
            ] {
                let mut broken = rule.clone();
                broken["allocation"]["weights"] = bad;
                assert!(history(&serde_json::to_vec(&broken)?).is_err());
            }
            fs::write(&local, rule.to_string())?;
            let matched = load(&directory)?.unwrap();
            assert!(matched.allocation.is_some());
            let public = serde_json::to_value(&matched)?;
            assert!(public.get("allocation").is_none() && public.get("changedAt").is_none());
            let mut other = rule.clone();
            other["layout"]["name"] = json!("Another");
            fs::write(&local, other.to_string())?;
            assert!(load(&directory)?.unwrap().allocation.is_none());
            fs::remove_file(directory.join("keyboard.json"))?;
            assert!(load(&directory)?.unwrap().allocation.is_some());
            crate::bundle::consolidate(&root)?;
            assert!(load(&directory)?.unwrap().allocation.is_some());
            select(&directory, Some(&example))?;
            assert!(load(&directory)?.unwrap().allocation.is_none());
            assert_eq!(fs::read(&local)?, other.to_string().as_bytes());
        }
        raw["unexpected"] = json!(true);
        fs::write(&bad, raw.to_string())?;
        assert!(select(&directory, Some(&bad)).is_err());
        assert_eq!(old, crate::config::read(&directory.join("keyboard.json"))?);
        select(&directory, None)?;
        assert!(load(&directory)?.is_none());
        Ok(())
    })();
    fs::remove_dir_all(root)?;
    result
}
