//! Keep favorites in the profile, independent of the disposable WebView cache.
use space_storage::config;
use std::{fs, io, path::Path};

fn valid(s: &str) -> bool {
    s.len() == 7 && s.starts_with('#') && s.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit)
}

pub(super) fn update(profile: &Path, toggle: Option<&str>) -> io::Result<Vec<String>> {
    let dir = profile.join("Config/SpaceColor");
    let path = dir.join("favorites.txt");
    let raw = config::read(&path)?;
    let mut colors = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for line in std::str::from_utf8(config::json_bytes(raw.as_deref().unwrap_or_default()))
        .map_err(io::Error::other)?
        .lines()
    {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if !valid(line) {
            return Err(io::Error::other("收藏格式错误"));
        }
        let hex = line.to_ascii_uppercase();
        if seen.insert(hex.clone()) {
            colors.push(hex);
        }
    }
    if let Some(value) = toggle {
        if !valid(value) {
            return Err(io::Error::other("无效色值"));
        }
        let hex = value.to_ascii_uppercase();
        if seen.contains(&hex) {
            colors.retain(|s| s != &hex);
        } else {
            colors.insert(0, hex);
        }
        if !space_storage::bundle::active(profile)? {
            for folder in [dir.parent().unwrap(), dir.as_path()] {
                match fs::create_dir(folder) {
                    Ok(()) => {}
                    Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                        space_platform::checked_dir(folder)?
                    }
                    Err(e) => return Err(e),
                }
            }
        }
        config::write_checked(&path, colors.join("\n").as_bytes(), raw.as_deref())?;
    }
    Ok(colors)
}

#[test]
fn accepts_only_opaque_hex() {
    assert!(valid("#00f2B1"));
    for s in ["#fff", "000000", "#abcd00\n", "#GGABff", "#00a你"] {
        assert!(!valid(s));
    }
}
