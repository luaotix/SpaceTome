fn app_icon(res: &mut Vec<u8>, path: &str) {
    icon_group(res, path, 1, 101);
}

fn icon_group(res: &mut Vec<u8>, path: &str, group_id: u16, base: u16) {
    println!("cargo:rerun-if-changed={path}");
    let ico = fs::read(path).unwrap();
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    let mut group = ico[..6].to_vec();
    for (i, entry) in ico[6..6 + 16 * count].chunks_exact(16).enumerate() {
        let len = u32::from_le_bytes(entry[8..12].try_into().unwrap()) as usize;
        let start = u32::from_le_bytes(entry[12..16].try_into().unwrap()) as usize;
        let id = base + i as u16;
        record(res, 3, id, &ico[start..start + len]);
        group.extend(&entry[..12]);
        group.extend(id.to_le_bytes());
    }
    record(res, 14, group_id, &group);
}
