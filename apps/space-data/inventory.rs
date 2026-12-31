//! On-demand, local overview. No background snapshots or raw file downloads.
use super::*;
use std::collections::BTreeMap;
use std::os::windows::fs::MetadataExt;

fn group(t: &str) -> &'static str {
    match t {
        "input_batches" | "input_retired" => "receipts",
        "source_days" => "legacy",
        "application_days" => "apps",
        "activity_days" => "days",
        "clipboard_days" => "clipboard",
        "app_icons" => "icons",
        "shortcut_bindings" | "action_totals" => "space",
        _ if t.starts_with("device_") => "devices",
        _ if t.starts_with("monitor_") => "monitor",
        _ if t.starts_with("sound_") => "sound",
        _ if t.starts_with("space_") => "space",
        _ if t.starts_with("raw_") => "raw",
        _ if t.starts_with("writing_") => "writing",
        _ => "other",
    }
}

// The pinned library has no dbstat. Follow SQLite's five-byte pointer map
// (https://sqlite.org/fileformat2.html#ptrmap) inside one read transaction.
// Include indexes/overflow pages. Cache resolved parents, bound corrupted chains.
fn allocation(c: &Connection, size: usize, count: usize) -> Result<BTreeMap<&'static str, usize>> {
    ensure!(
        size >= 512
            && count >= 2
            && size
                .checked_mul(count)
                .is_some_and(|n| n <= 64 * 1024 * 1024),
        "空间明细超出内存预算"
    );
    ensure!(
        c.query_row("PRAGMA auto_vacuum", [], |r| r.get::<_, i32>(0))? != 0,
        "无页映射"
    );
    let mut owner = vec![None; count + 1];
    owner[1] = Some("other");
    let mut stmt = c.prepare("SELECT rootpage,tbl_name FROM sqlite_schema WHERE rootpage>0")?;
    let mut rows = stmt.query([])?;
    while let Some(r) = rows.next()? {
        let page = r.get::<_, usize>(0)?;
        *owner.get_mut(page).context("无效根页")? = Some(group(&r.get::<_, String>(1)?));
    }
    let data = c.serialize("main")?;
    ensure!(data.len() == size * count, "快照大小变化");
    let stride = 1 + (size - usize::from(data[20])) / 5;
    let mut totals = BTreeMap::new();
    let mut chain = Vec::new();
    for page in 1..=count {
        let mut k = page;
        let kind = loop {
            ensure!(k > 0 && k <= count && chain.len() < count, "页映射无效");
            if let Some(id) = owner[k] {
                break id;
            }
            let map = 2 + ((k - 2) / stride) * stride;
            if map == k {
                break "other";
            }
            let off = (map - 1) * size + (k - map - 1) * 5;
            let entry = data.get(off..off + 5).context("映射越界")?;
            if entry[0] == 2 {
                break "other";
            }
            ensure!((3..=5).contains(&entry[0]), "未知页类型");
            chain.push(k);
            k = u32::from_be_bytes(entry[1..5].try_into()?) as usize;
        };
        for index in chain.drain(..) {
            owner[index] = Some(kind)
        }
        *totals.entry(kind).or_default() += size;
    }
    Ok(totals)
}

fn bytes(path: &Path) -> Result<u64> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.is_file() && m.file_attributes() & 0x400 == 0 => Ok(m.len()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(0),
        _ => bail!("无法获取文件大小"),
    }
}
fn tree(root: &Path, depth: u32) -> Result<u64> {
    ensure!(depth <= 12, "备份层级过多");
    let mut size = 0;
    for e in fs::read_dir(root)? {
        let e = e?;
        let m = e.metadata()?;
        if m.file_attributes() & 0x400 != 0 {
            continue;
        }
        size += if m.is_dir() {
            tree(&e.path(), depth + 1)?
        } else {
            m.len()
        };
    }
    Ok(size)
}
fn backups(profile: &Path) -> Result<(u64, Vec<Value>)> {
    let root = paths::at(profile, &["Backups"])?;
    if !root.try_exists()? {
        return Ok((0, vec![]));
    }
    let total = tree(&root, 0)?;
    let mut history = BTreeMap::new();
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let meta = entry.metadata()?;
        if meta.file_attributes() & 0x400 != 0 || !meta.is_dir() {
            continue;
        }
        let Ok(t) = chrono::NaiveDateTime::parse_from_str(
            &entry.file_name().to_string_lossy(),
            "%Y%m%d-%H%M%S-%f",
        ) else {
            continue;
        };
        let path = entry.path();
        let main = bytes(&path.join("SpaceData.db"))?;
        if main > 0 && bytes(&path.join("manifest.json"))? > 0 {
            let day = t
                .and_utc()
                .with_timezone(&chrono::Local)
                .date_naive()
                .to_string();
            history.insert(t, json!({"day":day,"bytes":main}));
        }
    }
    Ok((total, history.into_values().collect()))
}

// Read only sizes and fixed counters. A problem with optional personal files
// cannot prevent reading the statistics database or its own inventory.
fn personal(profile: &Path, dir: &Path) -> Result<(u64, Value)> {
    use space_storage::bundle;
    if !bundle::active(profile)? {
        return Ok((0, Value::Null));
    }
    let settings = bytes(&profile.join(bundle::DIR).join(bundle::FILE))?;
    let mut clip = 0;
    for suffix in ["", "-journal", "-wal", "-shm"] {
        clip += bytes(&dir.join(format!("{}{suffix}", clip::backup::NAME)))?;
    }
    let folder = paths::at(profile, &["Data", "SpaceNotes"])?;
    let mut docs = 0;
    let mut count = 0;
    if folder.try_exists()? {
        for entry in fs::read_dir(&folder)? {
            let file = entry?.path();
            if file
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("md"))
            {
                docs += bytes(&file)?;
                count += 1;
            }
        }
    }
    let version_bytes = bytes(&paths::at(
        profile,
        &["Backups", protection::versions::NAME],
    )?)?;
    let versions = if version_bytes == 0 {
        Some(json!({}))
    } else {
        protection::counts(profile).ok()
    };
    Ok((
        settings + clip + docs,
        json!({"clip":clip,"settings":settings,"notes":docs,"documents":count,
        "versionBytes":version_bytes,"versions":versions}),
    ))
}

// Only fixed projections can leave the service. Never return key sequences,
// note text, word lists, file paths, evidence, or raw batch identifiers.
const ITEMS: &[(&str, &str, &str)] = &[
    ("receipts", "day", "input_batches"),
    ("days", "day", "activity_days"),
    ("apps", "day", "application_days"),
    ("clipboard", "day", "clipboard_days"),
    ("legacy", "day", "source_days"),
    ("devices", "day", "device_rows"),
    ("sound", "day", "sound_spans WHERE app<>''"),
    ("writing", "day", "writing_days"),
    ("monitor", "day", "monitor_days"),
    ("space", "day", "space_days"),
    ("icons", "NULL", "app_icons WHERE status='ready'"),
    ("raw", "day", "raw_versions"),
    ("other", "NULL", "sqlite_schema WHERE type='table'"),
];
pub fn report(c: &Connection, profile: &Path, scope: &str) -> Result<Value> {
    if !devices::includes_monitor(c, scope)? {
        return Ok(json!({"local":false}));
    }
    static MEASURE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _guard = MEASURE.lock().unwrap_or_else(|e| e.into_inner());
    let dir = paths::at(profile, &["Data", "SpaceData"])?;
    let main = paths::database(&dir, "SpaceData.db")?;
    let page_size = c.query_row("PRAGMA page_size", [], |r| r.get::<_, usize>(0))?;
    let pages = c.query_row("PRAGMA page_count", [], |r| r.get::<_, usize>(0))?;
    let sizes = allocation(c, page_size, pages).ok();
    let mut items = vec![];
    for &(id, col, table) in ITEMS {
        if id == "clipboard" && !clipboard_stats::exists(c)? {
            continue;
        }
        if id == "devices" && !devices::enabled(c)? {
            continue;
        }
        let sql = format!("SELECT count(*),min({col}),max({col}) FROM {table}");
        let (n, a, b) = c.query_row(&sql, [], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, Option<String>>(2)?,
            ))
        })?;
        let size = sizes.as_ref().map(|s| s.get(id).copied().unwrap_or(0));
        items.push(json!({"id":id,"bytes":size,"count":n,"first":a,"last":b}));
    }
    let (backups, history) = backups(profile)?;
    let words = words::file(&dir)?;
    let mut logs = 0;
    for file in [&main, &words] {
        for suffix in ["-wal", "-shm", "-journal"] {
            let mut path = file.as_os_str().to_os_string();
            path.push(suffix);
            logs += bytes(Path::new(&path))?;
        }
    }
    let (ranges, covered) = c.query_row(
        "SELECT count(*),coalesce(sum(hi-lo+1),0) FROM input_retired",
        [],
        |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?)),
    )?;
    let images = c.query_row(
        "SELECT count(*) FROM writing_evidence WHERE byte_count>0",
        [],
        |r| r.get::<_, i64>(0),
    )?;
    let swept: Option<String> = c
        .query_row(
            "SELECT value FROM app_state WHERE key='receipt_sweep'",
            [],
            |r| r.get(0),
        )
        .optional()?;
    let disk = bytes(&main)?;
    let terms = bytes(&words)?;
    let (other, personal) = personal(profile, &dir).unwrap_or((0, json!({"unavailable":true})));
    Ok(
        json!({"local":true,"day":db::today(),"main":pages*page_size,"disk":disk,"logs":logs,"words":terms,
        "total":disk+logs+terms+backups+other,"personal":personal,"backups":backups,"history":history,"items":items,"ranges":ranges,
        "covered":covered,"swept":swept,"images":images,"measured":sizes.is_some()}),
    )
}

pub fn records(c: &Connection, scope: &str, id: &str, export: bool) -> Result<Value> {
    if !devices::includes_monitor(c, scope)? {
        return Ok(json!({"local":false}));
    }
    let (cols,sql)=match id {
        "sound"=>("日期,程序,开始,结束,时长秒","SELECT day,app,printf('%02d:%02d:%02d',start/3600,start%3600/60,start%60),printf('%02d:%02d:%02d',end/3600,end%3600/60,end%60),end-start FROM sound_spans WHERE app<>'' ORDER BY day DESC,start DESC,app"),
        "clipboard" if clipboard_stats::exists(c)?=>("日期,复制次数,粘贴次数,复制字符数","SELECT day,(SELECT sum(value) FROM json_each(body,'$.copyHours')),(SELECT sum(value) FROM json_each(body,'$.pasteHours')),json_extract(body,'$.characters') FROM clipboard_days ORDER BY day DESC"),
        "days"=>("日期,按键数,打字数","SELECT day,max(json_extract(summary,'$.keyPresses')) FILTER(WHERE source='keystats'),max(json_extract(summary,'$.totalChars')) FILTER(WHERE source='windinput') FROM activity_days GROUP BY day ORDER BY day DESC"),
        "apps"=>("日期,应用,按键数,左键点击","SELECT day,app,json_extract(metrics,'$.KeyPresses'),json_extract(metrics,'$.LeftClicks') FROM application_days ORDER BY day DESC,app"),
        "space"=>("日期,左空格,右空格","SELECT day,left_presses,right_presses FROM space_days ORDER BY day DESC"),
        "writing"=>("日期,字数,时长分钟","SELECT day,words,duration_minutes FROM writing_days ORDER BY day DESC"),
        "receipts"=>("日期,明细条数","SELECT day,count(*) FROM input_batches GROUP BY day ORDER BY day DESC"),
        "monitor"=>("日期,上传字节,下载字节","SELECT day,up,down FROM monitor_days ORDER BY day DESC"),
        "legacy"=>("日期,来源","SELECT day,source FROM source_days ORDER BY day DESC,source"),
        "raw"=>("日期,来源,文件版本数","SELECT day,source,count(*) FROM raw_versions GROUP BY day,source ORDER BY day DESC,source"),
        "devices" if devices::enabled(c)?=>("日期,类型,条数","SELECT day,kind,count(*) FROM device_rows GROUP BY day,kind ORDER BY day DESC,kind"),
        "icons"=>("应用,图标字符数","SELECT app_id,length(data_uri) FROM app_icons WHERE status='ready' ORDER BY app_id"),
        _=>bail!("未知分类")
    };
    let headers: Vec<_> = cols.split(',').collect();
    let limit = if export { 50000 } else { 5 };
    let mut stmt = c.prepare(&format!("{sql} LIMIT ?"))?;
    let mut rows = stmt.query([limit + 1])?;
    let mut out = vec![];
    while let Some(r) = rows.next()? {
        let mut row = vec![];
        for i in 0..headers.len() {
            use rusqlite::types::ValueRef::*;
            row.push(match r.get_ref(i)? {
                Null => Value::Null,
                Integer(n) => json!(n),
                Real(n) => json!(n),
                Text(s) => json!(std::str::from_utf8(s)?),
                _ => bail!("不支持的字段"),
            });
        }
        out.push(row)
    }
    let more = out.len() > limit;
    out.truncate(limit);
    Ok(json!({"local":true,"headers":headers,"rows":out,"more":more}))
}
