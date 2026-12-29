//! Compile one catalogue for help, physical gestures, output and scoring.
use serde_json::Value;
use std::{collections::HashMap, env, fs, path::PathBuf};
fn vk(s: &str) -> u16 {
    match s {
        "F1" => 112,
        "F2" => 113,
        "F3" => 114,
        "" => 0,
        "F6" => 117,
        "F7" => 118,
        "F9" => 120,
        "F10" => 121,
        "-" => 189,
        "=" => 187,
        "." => 190,
        "\x60" => 192,
        "[" => 219,
        "]" => 221,
        "'" => 222,
        "/" => 191,
        "\\" => 220,
        _ if s.len() == 1 && s.as_bytes()[0].is_ascii_alphanumeric() => s.as_bytes()[0] as u16,
        _ => panic!("Unknown binding {s:?}"),
    }
}
fn main() {
    let path = "shortcut-actions.json";
    println!("cargo:rerun-if-changed={path}");
    let rows: Vec<Value> = serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(rows.len(), 56);
    let mut by_key = HashMap::new();
    for (i, row) in rows.iter().enumerate() {
        assert_eq!(row["id"], i);
        if i == 0 {
            continue;
        }
        let key = row["runtime"]["wordKey"]
            .as_str()
            .or(row["key"].as_str())
            .unwrap()
            .replace('＋', "+");
        assert!(key.is_empty() || by_key.insert(key, i).is_none());
    }
    let mut code = String::from("pub static BINDINGS:[Binding;55]=[\n");
    let mut seen = std::collections::HashSet::new();
    for (id, row) in rows.iter().enumerate().skip(1) {
        let rule = &row["runtime"];
        let keys = row["key"].as_str().unwrap().replace('＋', "+");
        assert!((keys.is_empty() && id >= 51) || (!keys.is_empty() && seen.insert(keys.clone())));
        let word_id = if keys.is_empty() { id } else { by_key[&keys] };
        let (leader, key) = keys
            .split_once('+')
            .map_or((0, keys.as_str()), |(a, b)| (vk(a), b));
        let vk = vk(key);
        let once = rule["once"].as_bool().unwrap_or(false);
        let explicit_side = rule["explicitSide"].as_bool().unwrap_or(false);
        let label = rule["help"].as_str().or(row["label"].as_str()).unwrap();
        let out = rule["output"]
            .as_str()
            .or(row["simulatedOutput"].as_str())
            .unwrap();
        let action = match rule["effect"].as_str().unwrap() {
            "Tool" => format!(
                "Command(Tool::{})",
                match out {
                    "help" => "Help",
                    tool @ ("SpaceNotes" | "SpaceLayout" | "Jilu" | "Snippets" | "Mixer"
                    | "Monitor" | "AppNetwork" | "Settings" | "PickColor") => tool,
                    "page-up" => "PageUp",
                    "page-down" => "PageDown",
                    "word" => "ToggleWordMode",
                    "third" => "ToggleThirdCandidate",
                    _ => panic!("Unknown tool"),
                }
            ),
            "Chord" => format!("Chord({out:?})"),
            "Text" => format!("Text({out:?},{})", id == 34),
            "Pair" => format!("Pair({out:?})"),
            "Clock" => "Stamp".into(),
            _ => panic!("Unknown effect"),
        };
        code.push_str(&format!("Binding{{id:{id},leader:{leader},vk:{vk},keys:{keys:?},label:{label:?},action:{action},once:{once},word_id:{word_id},explicit_side:{explicit_side}}},\n"));
    }
    code.push_str("];\n");
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("bindings.rs"),
        code,
    )
    .unwrap();
}
