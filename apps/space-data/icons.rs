//! Only read declared PNGs and mapped PE resources when explicitly requested.
use super::*;
use base64::Engine;
use paths::{at, Settings};
use std::{
    collections::{HashMap, HashSet},
    io::{Cursor, Read, Seek, SeekFrom},
    os::windows::fs::OpenOptionsExt,
};
use windows_sys::Win32::{
    Graphics::Gdi::*, Storage::FileSystem::FILE_SHARE_READ, UI::WindowsAndMessaging::*,
};

fn u16_at(data: &[u8], pos: usize) -> Result<u16> {
    Ok(u16::from_le_bytes(
        data.get(pos..pos + 2).context("截断")?.try_into()?,
    ))
}
fn u32_at(data: &[u8], pos: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(
        data.get(pos..pos + 4).context("截断")?.try_into()?,
    ))
}
fn section(path: &Path) -> Result<(u32, Vec<u8>)> {
    let mut f = fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(path)?;
    let mut dos = [0u8; 64];
    f.read_exact(&mut dos)?;
    ensure!(dos.starts_with(b"MZ"), "无效 PE");
    f.seek(SeekFrom::Start(u32_at(&dos, 60)? as u64))?;
    let mut head = [0u8; 24];
    f.read_exact(&mut head)?;
    ensure!(head.starts_with(b"PE\0\0"), "无效 PE");
    let mut opt = vec![0; u16_at(&head, 20)? as usize];
    f.read_exact(&mut opt)?;
    let index = match u16_at(&opt, 0)? {
        0x20b => 128,
        0x10b => 112,
        _ => bail!("无效 PE"),
    };
    let rva = u32_at(&opt, index)?;
    let size = u32_at(&opt, index + 4)?;
    ensure!((16..=64 * 1024 * 1024).contains(&size), "资源大小无效");
    for _ in 0..u16_at(&head, 6)?.min(96) {
        let mut entry = [0u8; 40];
        f.read_exact(&mut entry)?;
        let Some(delta) = rva.checked_sub(u32_at(&entry, 12)?) else {
            continue;
        };
        if delta as u64 + size as u64 > u32_at(&entry, 16)? as u64 {
            continue;
        }
        f.seek(SeekFrom::Start(u32_at(&entry, 20)? as u64 + delta as u64))?;
        let mut data = vec![0; size as usize];
        f.read_exact(&mut data)?;
        return Ok((rva, data));
    }
    bail!("无图标资源")
}
fn resource(data: &[u8], rva: u32, kind: u32, name: Option<u32>) -> Result<&[u8]> {
    let entry = |p: usize, id: Option<u32>, dir: bool| -> Result<usize> {
        let count = u16_at(data, p + 12)? as usize + u16_at(data, p + 14)? as usize;
        for i in 0..count {
            let off = p + 16 + i * 8;
            if id.is_some() && id != Some(u32_at(data, off)?) {
                continue;
            }
            let ptr = u32_at(data, off + 4)?;
            ensure!((ptr >> 31 == 1) == dir, "资源层级无效");
            return Ok((ptr & 0x7fffffff) as usize);
        }
        bail!("资源缺失")
    };
    let leaf = entry(entry(entry(0, Some(kind), true)?, name, true)?, None, false)?;
    let start = u32_at(data, leaf)?
        .checked_sub(rva)
        .context("资源偏移无效")? as usize;
    let size = u32_at(data, leaf + 4)? as usize;
    ensure!((1..=1024 * 1024).contains(&size), "图标超限");
    data.get(start..start + size).context("资源被截断")
}
fn icon_bytes(path: &Path) -> Result<Vec<u8>> {
    let (rva, data) = section(path)?;
    let group = resource(&data, rva, 14, None)?;
    ensure!(
        u16_at(group, 0)? == 0 && u16_at(group, 2)? == 1,
        "图标组无效"
    );
    let n = u16_at(group, 4)? as usize;
    ensure!(n > 0 && group.len() >= 6 + 14 * n, "空图标");
    let mut best = u32::MAX;
    let mut index = 0;
    for i in 0..n {
        let p = 6 + 14 * i;
        let size = if group[p] == 0 { 256 } else { group[p] as u32 };
        let cost = (if size >= 32 { size - 32 } else { 288 - size }) * 128
            + u16_at(group, p + 6)?.abs_diff(32) as u32;
        if cost < best {
            best = cost;
            index = u16_at(group, p + 12)? as u32;
        }
    }
    Ok(resource(&data, rva, 3, Some(index))?.to_vec())
}
fn rgba(data: &[u8]) -> Result<Vec<u8>> {
    unsafe {
        let icon =
            CreateIconFromResourceEx(data.as_ptr(), data.len() as u32, 1, 0x30000, 32, 32, 0);
        let _icon = space_platform::window::Icon::from_raw(icon);
        ensure!(icon != 0, "图标解码失败");
        let memory = space_platform::gdi::MemoryDc::new(0);
        let dc = memory.raw();
        let mut bits = std::ptr::null_mut();
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = 32;
        info.bmiHeader.biHeight = -32;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        let bitmap = CreateDIBSection(dc, &info, 0, &mut bits, 0, 0);
        let bitmap = space_platform::gdi::Object::from_raw(bitmap);
        ensure!(
            dc != 0 && bitmap.raw() != 0 && !bits.is_null(),
            "创建图标画布失败"
        );
        let selected = space_platform::gdi::Selection::select(dc, bitmap.raw());
        ensure!(selected.valid(), "选择图标位图失败");
        let draw = |background: u8| -> Result<Vec<u8>> {
            std::ptr::write_bytes(bits.cast::<u8>(), background, 4096);
            ensure!(
                DrawIconEx(dc, 0, 0, icon, 32, 32, 0, 0, DI_NORMAL) != 0 && GdiFlush() != 0,
                "绘制失败"
            );
            Ok(std::slice::from_raw_parts(bits.cast::<u8>(), 4096).to_vec())
        };
        let (black, white) = (draw(0)?, draw(255)?);
        let mut out = vec![0u8; 4096];
        for i in (0..4096).step_by(4) {
            let a = 255 - white[i + 1].saturating_sub(black[i + 1]) as u32;
            if a == 0 {
                continue;
            }
            for ch in 0..3 {
                out[i + ch] = ((black[i + 2 - ch] as u32 * 255 + a / 2) / a).min(255) as u8;
            }
            out[i + 3] = a as u8;
        }
        Ok(out)
    }
}
fn encode(path: &Path) -> Result<Vec<u8>> {
    let raw = rgba(&icon_bytes(path)?)?;
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, 32, 32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_filter(png::Filter::NoFilter);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&raw)?;
    writer.finish()?;
    Ok(bytes)
}
fn uri(dir: &Path, id: &str, paths: &HashMap<String, PathBuf>) -> Result<String> {
    ensure!(
        id != "unknown" && paths::name_ok(id) && id.encode_utf16().count() <= 120,
        "未知应用"
    );
    let input = at(dir, &[&format!("{id}.png")])?;
    let raw = if input.try_exists()? {
        paths::read(&input, 65536)?
    } else {
        encode(paths.get(id).context("无映射")?)?
    };
    ensure!(raw.ends_with(b"\0\0\0\0IEND\xaeB\x60\x82"), "PNG 末尾无效");
    let mut decoder = png::Decoder::new(Cursor::new(&raw));
    decoder.set_limits(png::Limits { bytes: 1024 * 1024 });
    let mut reader = decoder.read_info()?;
    let info = reader.info();
    ensure!(
        info.width <= 64
            && info.height <= 64
            && info.bit_depth == png::BitDepth::Eight
            && !info.interlaced
            && info.animation_control.is_none(),
        "不支持图标格式"
    );
    let mut buf = [0; 64 * 64 * 4];
    reader.next_frame(&mut buf)?;
    reader.finish()?;
    Ok(format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(&raw)
    ))
}
pub async fn sync(store: db::Store, profile: PathBuf) -> Result<()> {
    let pending = store
        .read(|c| {
            let mut stmt = c.prepare("SELECT app_id FROM app_icons WHERE status='ready'")?;
            let ready = stmt
                .query_map([], |r| r.get::<_, String>(0))?
                .collect::<rusqlite::Result<HashSet<_>>>()?;
            let mut stmt = c.prepare("SELECT DISTINCT app FROM application_days")?;
            let ids = stmt
                .query_map([], |r| Ok(r.get::<_, String>(0)?.trim().to_lowercase()))?
                .collect::<rusqlite::Result<HashSet<_>>>()?;
            Ok(ids.difference(&ready).cloned().collect::<Vec<_>>())
        })
        .await?;
    let entries = tokio::task::spawn_blocking(move || -> Result<Vec<_>> {
        let dir = at(&profile, &["Sources", "Icons"])?;
        let settings = Settings::new(&profile)?;
        let mut mapping = HashMap::new();
        if let Some(items) = settings.data.get("appIcons") {
            for (k, v) in items.as_object().context("图标配置无效")? {
                let id = k.trim().to_lowercase();
                ensure!(
                    paths::name_ok(&id)
                        && id.encode_utf16().count() <= 120
                        && v.as_str()
                            .is_some_and(|s| s.to_lowercase().ends_with(".exe")),
                    "图标映射无效"
                );
                ensure!(
                    mapping.insert(id, settings.resolve(v)?).is_none(),
                    "重复图标"
                );
            }
        }
        Ok(pending
            .into_iter()
            .map(|id| {
                let data = uri(&dir, &id, &mapping).ok();
                (id, data)
            })
            .collect())
    })
    .await??;
    if entries.is_empty() {
        return Ok(());
    }
    store.write(move|c|{
        let now=db::stamp();
        for (id,data) in entries{
            c.execute("INSERT INTO app_icons(app_id,status,data_uri,captured_at,attempted_at) VALUES(?,?,?,?,?)
                ON CONFLICT(app_id) DO UPDATE SET status=excluded.status,data_uri=excluded.data_uri,captured_at=excluded.captured_at,attempted_at=excluded.attempted_at WHERE app_icons.status='missing'",
                params![id,if data.is_some(){"ready"}else{"missing"},data,data.as_ref().map(|_|&now),now])?;
        }
        Ok(())
    }).await
}
