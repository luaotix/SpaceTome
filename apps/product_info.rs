fn record(bytes: &mut Vec<u8>, kind: u16, id: u16, data: &[u8]) {
    // Fixed-size RESOURCEHEADER with ordinal type/name, neutral language.
    for word in [
        u32::try_from(data.len()).unwrap(),
        32,
        (u32::from(kind) << 16) | 0xffff,
        (u32::from(id) << 16) | 0xffff,
        0,
        if kind == 0 { 0 } else { 0x1030 },
        0,
        0,
    ] {
        bytes.extend_from_slice(&word.to_le_bytes());
    }
    bytes.extend_from_slice(data);
    bytes.resize(bytes.len().next_multiple_of(4), 0);
}

fn utf16(s: &str) -> Vec<u8> {
    s.encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect()
}
fn block(key: &str, text: bool, value: &[u8], children: &[Vec<u8>]) -> Vec<u8> {
    let mut b = vec![0, 0];
    b.extend(((value.len() / if text { 2 } else { 1 }) as u16).to_le_bytes());
    b.extend(u16::from(text).to_le_bytes());
    b.extend(utf16(key));
    for bytes in std::iter::once(value).chain(children.iter().map(Vec::as_slice)) {
        b.resize(b.len().next_multiple_of(4), 0);
        b.extend(bytes);
    }
    let len = b.len() as u16;
    b[..2].copy_from_slice(&len.to_le_bytes());
    b
}
fn version(bin: &str) -> Vec<u8> {
    let v = env::var("CARGO_PKG_VERSION").unwrap();
    let num = |key| env::var(key).unwrap().parse::<u32>().unwrap();
    let hi = num("CARGO_PKG_VERSION_MAJOR") << 16 | num("CARGO_PKG_VERSION_MINOR");
    let lo = num("CARGO_PKG_VERSION_PATCH") << 16;
    let fixed = [
        0xfeef04bd,
        0x10000,
        hi,
        lo,
        hi,
        lo,
        0x3f,
        if v.contains('-') { 2 } else { 0 },
        0x40004,
        1,
        0,
        0,
        0,
    ]
    .into_iter()
    .flat_map(u32::to_le_bytes)
    .collect::<Vec<_>>();
    let (name, desc) = match bin {
        "SpaceNotes" => ("SpaceNotes.exe", "便笺 · SpaceNotes"),
        "SpaceLayout" => ("SpaceLayout.exe", "窗序 · SpaceLayout"),
        "SpaceData" => ("SpaceData.exe", "数据服务 · SpaceData"),
        "SpaceMonitor" => ("SpaceMonitor.exe", "机况 · SpaceMonitor"),
        "SpaceTome" => ("SpaceTome.exe", "SpaceTome"),
        "SpaceWindLink" => ("SpaceWindLink.exe", "清风关联 · SpaceWindLink"),
        "SpaceTransfer" => ("SpaceTransfer.exe", "迹录数据迁移 · SpaceTransfer"),
        _ => panic!("unknown program {bin}"),
    };
    let strings = [
        ("ProductName", "SpaceTome"),
        ("FileDescription", desc),
        ("OriginalFilename", name),
        ("ProductVersion", &v),
        ("FileVersion", &v),
    ]
    .map(|(k, v)| block(k, true, &utf16(v), &[]));
    let table = block("080404B0", true, &[], &strings);
    let lang = block("Translation", false, &[4, 8, 176, 4], &[]);
    block(
        "VS_VERSION_INFO",
        false,
        &fixed,
        &[
            block("StringFileInfo", true, &[], &[table]),
            block("VarFileInfo", true, &[], &[lang]),
        ],
    )
}
// Keep the F1 keyboard group separate from the application and tray group.
