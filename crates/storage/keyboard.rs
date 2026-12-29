//! A split keyboard is enabled only by an explicitly imported data file.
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
    match crate::config::read(&directory.join("keyboard.json"))? {
        Some(raw) if raw != b"null" => parse(&raw).map(Some),
        _ => Ok(None),
    }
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
        let mut raw: serde_json::Value = serde_json::from_slice(&fs::read(example)?)?;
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
