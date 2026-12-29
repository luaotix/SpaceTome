//! Opt-in evidence from synthetic distributions on noninteractive stations.
//! Nothing is accepted from callers except a bounded sequence and a module.
use space_theme::Module;
use std::{fs, io::Write, path::PathBuf};
pub const FRAME: u32 = 0x8000 + 620;
pub fn target(module: Module, seq: usize) -> Option<PathBuf> {
    // WebView previews are asynchronous. The same-window run uses eight
    // snapshots plus a distinct wheel and favorites frame per active theme.
    let limit = if module == Module::Color { 32 } else { 12 };
    if !crate::isolated_station()
        || !(1..=limit).contains(&seq)
        || std::env::var("SPACE_TEST_THEME_FRAMES").as_deref() != Ok("1")
    {
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    let (root, station, prefix) = if module == Module::Tools {
        // The portable entry point sits beside Modules. Its transfer peer
        // runs from Modules/SpaceData in the same synthetic installation.
        let root = if exe.file_name()? == "SpaceWindLink.exe" {
            exe.parent()?
        } else {
            crate::install::root_for(&exe)?
        };
        let station = root.parent()?;
        crate::checked_dir(station).ok()?;
        (root, station, "pairs-transfer-")
    } else {
        let root = crate::install::root_for(&exe)?;
        let prefix = if matches!(module, Module::Host | Module::Clip)
            && root.file_name()?.to_str()?.starts_with("pairs-clip-")
        {
            "pairs-clip-"
        } else {
            "pairs-launcher-"
        };
        (root, root, prefix)
    };
    if !station.file_name()?.to_str()?.starts_with(prefix)
        || station.parent()?.file_name()? != ".artifacts"
    {
        return None;
    }
    let dir = root.join("frames");
    crate::checked_dir(root).ok()?;
    crate::checked_dir(&dir).ok()?;
    let ext = if module == Module::Color {
        "png"
    } else {
        "bmp"
    };
    Some(dir.join(format!("{seq:02}-{module:?}.{ext}")))
}
pub fn paint(h: isize, module: Module, seq: usize) -> isize {
    let Some(path) = target(module, seq) else {
        return 0;
    };
    let Some((bytes, pixel)) = space_platform::gdi::print_client(h) else {
        return 0;
    };
    if fs::File::create_new(path)
        .and_then(|mut f| f.write_all(&bytes))
        .is_err()
    {
        return 0;
    }
    pixel as isize + 1
}
