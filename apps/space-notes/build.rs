//! Build script only. LLD accepts standard Win32 .res files directly, so the
//! standalone checkout needs no system resource compiler or external SDK.
use std::{env, fs, path::PathBuf};

include!("../product_info.rs");
fn main() {
    println!("cargo:rerun-if-changed=SpaceNotes.manifest");
    println!("cargo:rerun-if-changed=SpaceNotes.ico");
    println!("cargo:rerun-if-changed=../product_info.rs");
    let icon = include_bytes!("SpaceNotes.ico");
    let mut resources = vec![];
    record(&mut resources, 0, 0, &[]);
    record(&mut resources, 24, 1, include_bytes!("SpaceNotes.manifest")); // RT_MANIFEST
                                                                          // RT_GROUP_ICON uses image resource IDs in place of the ICO's byte offsets.
    let mut group = icon[..6].to_vec();
    let count = u16::from_le_bytes(icon[4..6].try_into().unwrap());
    for id in 1..=count {
        let entry = &icon[6 + (id - 1) as usize * 16..];
        let len = u32::from_le_bytes(entry[8..12].try_into().unwrap()) as usize;
        let start = u32::from_le_bytes(entry[12..16].try_into().unwrap()) as usize;
        record(&mut resources, 3, id, &icon[start..start + len]); // RT_ICON
        group.extend_from_slice(&entry[..12]);
        group.extend_from_slice(&id.to_le_bytes());
    }
    record(&mut resources, 16, 1, &version("SpaceNotes"));
    record(&mut resources, 14, 1, &group);
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("SpaceNotes.res");
    fs::write(&out, resources).unwrap();
    println!("cargo:rustc-link-arg-bin=SpaceNotes={}", out.display());
}
