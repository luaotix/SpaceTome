//! Offline operations are shared by the Win32 tool and the isolated harness.
//! Limit the CLI to --profile in private/.artifacts. Daily imports have a
//! separate interactive preview, backup and exclusive lease.
use super::*;
use exchange::{Item, Package};
use rusqlite::TransactionBehavior;
pub fn main_file(data: &Path) -> Result<PathBuf> {
    paths::database(data, "SpaceData.db")
}
fn seed_tables(
    c: &Connection,
    family: &str,
    local: &Device,
    anchor: &Device,
    meta: &Value,
) -> Result<()> {
    ensure!(!enabled(c)?, "此目录已有设备标记");
    c.execute_batch(include_str!("schema.sql"))?;
    save_device(&local, c)?;
    save_device(&anchor, c)?;
    c.execute(
        "INSERT INTO device_workspace(single,format,family,local,anchor,started,metadata,epoch)
      VALUES(1,?,?,?,?,?,?,1)",
        params![
            FORMAT,
            family,
            local.id,
            anchor.id,
            db::stamp(),
            meta.to_string()
        ],
    )?;
    Ok(())
}

pub(crate) fn init_host(data: &Path) -> Result<Value> {
    fs::create_dir_all(data)?;
    let main = main_file(data)?;
    if !main.try_exists()? {
        db::initialize(&main, None)?;
    }
    let mut db = db::open(&main, true, false)?;
    maintenance::verify(&db)?;
    let c = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if enabled(&c)? {
        let w = Workspace::require(&c)?;
        ensure!(w.host(), "当前资料不是主机");
        return Ok(view::info(&w, ""));
    }
    let anchor = new_device("主机既有资料", "Desktop", "history")?;
    let local = new_device("主机", "Desktop", "local")?;
    seed_tables(
        &c,
        &random_id()?,
        &local,
        &anchor,
        &records::metadata(&c, data)?,
    )?;
    let batch = begin_batch(&c, &random_id()?, "seed", &json!({}))?;
    let mut count = 0;
    for ((k, d), v) in records::local(&c, data, START, END)? {
        exchange::insert(&Item::new(&k, &d, v, ""), &c, batch, &anchor.id, "")?;
        count += 1;
    }
    changed(&c, false)?;
    runtime::activate(&c, false)?;
    let mut result = view::info(&Workspace::require(&c)?, "");
    result["rows"] = json!(count);
    verify(&c)?;
    c.commit()?;
    Ok(result)
}
/// Create an independent member of this device group. The destination is
/// new. Only normalized statistical tables are copied, never an installation.
fn seed_device(data: &Path, dest: &Path) -> Result<Value> {
    ensure!(!dest.try_exists()?, "目标已有资料。请选择新的空目录");
    let stage = db::Staging::near(dest)?;
    let from = db::open(&main_file(data)?, false, false)?;
    let w = Workspace::require(&from)?;
    ensure!(w.host(), "请从资料组主机为新电脑准备资料");
    fs::create_dir(stage.join("Data"))?;
    fs::create_dir(stage.join("Data/SpaceNotes"))?;
    fs::create_dir(stage.join("Runtime"))?;
    fs::create_dir(stage.join("Backups"))?;
    space_storage::bundle::create_empty(&stage)?;
    let target = paths::at(&stage, &["Data", "SpaceData"])?;
    let file = main_file(&target)?;
    ensure!(
        !file.try_exists()?,
        "请使用空白目标，更新程序时不要覆盖资料"
    );
    fs::create_dir_all(&target)?;
    db::initialize(&file, None)?;
    let mut db = db::open(&file, true, false)?;
    let c = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let local = new_device("新电脑", space_core::EDITION, "local")?;
    seed_tables(
        &c,
        &w.family,
        &local,
        &w.devices[&w.anchor],
        &records::metadata(&from, data)?,
    )?;
    let batch = begin_batch(&c, &random_id()?, "seed", &json!({}))?;
    // Preserve existing owners and the original anchor on later additions.
    for d in w.devices.values() {
        save_device(d, &c)?;
    }
    let mut count = 0;
    let mut q = from.prepare(
        "SELECT owner,kind,day,body,base,zone,digest,ancestors FROM device_current ORDER BY id",
    )?;
    let mut it = q.query([])?;
    while let Some(row) = it.next()? {
        let owner: String = row.get(0)?;
        let item = Item {
            kind: row.get(1)?,
            day: row.get(2)?,
            value: serde_json::from_str(&row.get::<_, String>(3)?)?,
            base: row.get(4)?,
            zone: row.get(5)?,
            digest: row.get(6)?,
            ancestors: serde_json::from_str(&row.get::<_, String>(7)?)?,
        };
        exchange::insert(&item, &c, batch, &owner, "")?;
        count += 1;
    }
    let current = exchange::export(&from, data, START, END, false)?;
    for (owner, peak) in view::wind_peaks(&from)? {
        c.execute(
            "INSERT INTO device_wind_peaks VALUES(?,?,?)",
            params![owner, batch, peak],
        )?;
    }
    for s in current.streams {
        if let Some(peak) = s.wind_peak {
            c.execute(
                "INSERT INTO device_wind_peaks VALUES(?,?,?)",
                params![s.device.id, batch, peak],
            )?;
        }
        for item in s.rows {
            exchange::insert(&item, &c, batch, &s.device.id, "")?;
            count += 1;
        }
    }
    let mut q=from.prepare("SELECT kind,day,signature,decision FROM device_choices d JOIN device_batches b ON d.batch=b.id WHERE b.undone IS NULL ORDER BY d.batch")?;
    let mut it = q.query([])?;
    while let Some(r) = it.next()? {
        c.execute(
            "INSERT OR REPLACE INTO device_choices VALUES(?,?,?,?,?)",
            params![
                batch,
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?
            ],
        )?;
    }
    c.execute(
        "INSERT INTO app_state VALUES('device_replica','1'),('device_first_use','1')",
        [],
    )?;
    changed(&c, false)?;
    verify(&c)?;
    let mut result = view::info(&Workspace::require(&c)?, "");
    result["rows"] = json!(count);
    c.commit()?;
    crate::monitor::start_empty(&mut db)?;
    maintenance::verify(&db)?;
    db.execute_batch("PRAGMA journal_mode=DELETE;")?;
    drop(db);
    use space_storage::install::{DAILY_MARKER, DAILY_STAMP};
    fs::write(stage.join(DAILY_MARKER), DAILY_STAMP)?;
    stage.install(dest)?;
    Ok(result)
}
pub fn prepare_device(profile: &Path, data: &Path, dir: &Path) -> Result<Value> {
    let folder = paths::local(dir.to_str().context("请选择本地空目录")?)?;
    space_storage::checked_dir(&folder)?;
    let root = runtime::root(profile)?.canonicalize()?;
    let output = folder.canonicalize()?;
    ensure!(
        !output
            .to_string_lossy()
            .to_lowercase()
            .starts_with(&(root.to_string_lossy().to_lowercase() + "\\"))
            && output != root,
        "请在程序目录之外准备新资料"
    );
    ensure!(
        fs::read_dir(&folder)?.next().transpose()?.is_none(),
        "目录已有其他文件，请选择空目录"
    );
    ensure!(!pending(profile)?, "{PENDING_INPUT}");
    seed_device(data, &folder.join(space_storage::PROFILE_DIR))
}
pub fn verify(c: &Connection) -> Result<()> {
    let Some(w) = Workspace::get(c)? else {
        return Ok(());
    };
    ensure!(
        w.local != w.anchor && w.devices[&w.anchor].origin == "history",
        "设备标记不一致"
    );
    let mut q = c.prepare("SELECT kind,day,digest,body,summary FROM device_rows")?;
    let mut items = q.query([])?;
    while let Some(row) = items.next()? {
        let kind: String = row.get(0)?;
        let day: String = row.get(1)?;
        let v: Value = serde_json::from_str(&row.get::<_, String>(3)?)?;
        ensure!(
            KINDS.contains(&kind.as_str())
                && db::is_day(&day)
                && digest(&kind, &v) == row.get::<_, String>(2)?
                && records::compact(&kind, &v)
                    == serde_json::from_str::<Value>(&row.get::<_, String>(4)?)?,
            "设备记录完整性检查未通过"
        );
    }
    Ok(())
}
pub(super) const PENDING_INPUT: &str = "统计尚未完成提交。检查磁盘空间和权限，用「SpaceTome.exe」恢复记录，打开「运行状态」，点击「保存统计」后重试。";
pub fn pending(profile: &Path) -> Result<bool> {
    let dir = paths::at(profile, &["Data", "SpaceInput", "Pending"])?;
    if !dir.try_exists()? {
        return Ok(false);
    }
    for p in fs::read_dir(&dir)? {
        let p = p?;
        if p.file_type()?.is_file() {
            return Ok(true);
        }
    }
    Ok(false)
}
pub fn rename(c: &Connection, owner: &str, name: &str) -> Result<Value> {
    ensure!(valid_label(name), "设备名称不能为空或超过 36 个字");
    let w = Workspace::require(c)?;
    ensure!(
        owner != w.anchor && w.devices.contains_key(owner),
        "请选择可修改的设备名称"
    );
    c.execute(
        "UPDATE device_info SET label=? WHERE id=?",
        params![name, owner],
    )?;
    changed(c, false)?;
    Ok(json!({"ok":true}))
}
pub use crate::paths::space_required;
fn preflight(data: &Path) -> Result<()> {
    // A full SQLite backup plus its committed WAL, independent of the daily quota.
    let mut size = 1024 * 1024;
    for path in [main_file(data)?, words::file(data)?] {
        let mut wal = path.as_os_str().to_owned();
        wal.push("-wal");
        for f in [path, PathBuf::from(wal)] {
            if f.try_exists()? {
                size += fs::metadata(&f)?.len();
            }
        }
    }
    space_required(data, size)
}
pub fn with_write<T>(
    profile: &Path,
    data: &Path,
    backup: bool,
    op: impl FnOnce(&Connection) -> Result<T>,
) -> Result<T> {
    ensure!(!pending(profile)?, "{}", PENDING_INPUT);
    crate::monitor::ensure_settled(profile)?;
    let mut db = db::open(&main_file(data)?, true, false)?;
    let c = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if backup {
        preflight(data)?;
        maintenance::backup(profile, data)?;
    }
    let value = op(&c)?;
    if backup {
        maintenance::verify(&c)?;
    }
    c.commit()?;
    Ok(value)
}
pub fn preview(c: &Connection, data: &Path, pack: &Package) -> Result<Value> {
    let tx = c.unchecked_transaction()?;
    let v = exchange::apply(&tx, data, pack)?;
    tx.rollback()?;
    Ok(v)
}
pub fn report(c: &Connection, data: &Path) -> Result<Value> {
    let (problems, mut info) = view::conflicts(c, data)?;
    info["conflicts"] = json!(problems);
    info["journal"] = exchange::journal(c)?;
    Ok(info)
}
pub fn verify_result(v: &Value, expected: &str) -> Result<()> {
    ensure!(
        hash(v.to_string()) == expected,
        "预览后文件或本机统计有变化，请重新查看差异"
    );
    Ok(())
}
pub fn command(profile: &Path, data: &Path, args: &[String]) -> Result<()> {
    let mut parts = args.iter().map(String::as_str);
    let verb = parts.next().context("设备维护命令不完整")?;
    let a = parts.collect::<Vec<_>>();
    let result = match (verb, a.as_slice()) {
        ("init-host", []) => init_host(data)?,
        ("seed", [dst]) => seed_device(data, &paths::isolated(dst)?)?,
        ("export", [file, lo, hi]) => with_write(profile, data, false, |c| {
            let p = exchange::export(c, data, lo, hi, true)?;
            exchange::write(&p, &paths::isolated(file)?)?;
            exchange::describe(&p)
        })?,
        ("preview", [file]) => {
            let c = db::open(&main_file(data)?, true, false)?;
            preview(&c, data, &exchange::read(&paths::isolated(file)?)?)?
        }
        ("import", [file, sig]) => {
            let p = exchange::read(&paths::isolated(file)?)?;
            with_write(profile, data, true, |c| {
                let result = exchange::apply(c, data, &p)?;
                verify_result(&result, sig)?;
                Ok(result)
            })?
        }
        ("undo", [id]) => with_write(profile, data, true, |c| {
            exchange::undo(c, id.parse()?)?;
            Ok(json!({"ok":true}))
        })?,
        ("resolve", [req]) => with_write(profile, data, true, |c| {
            view::resolve(c, data, &strict::parse(req.as_bytes(), 18)?)
        })?,
        ("fork", []) => {
            fork(profile, data, true)?;
            json!({"ok":true})
        }
        ("activate", []) => {
            fork(profile, data, false)?;
            json!({"ok":true})
        }
        ("report", []) => report(&db::open(&main_file(data)?, false, false)?, data)?,
        ("verify", []) => {
            let c = db::open(&main_file(data)?, false, false)?;
            maintenance::verify(&c)?;
            let w = Workspace::require(&c)?;
            let mut result = view::info(&w, "");
            result["days"] = json!(view::provenance(&c, data)?["days"]
                .as_object()
                .unwrap()
                .len());
            result
        }
        _ => bail!("未知设备维护命令"),
    };
    println!(
        "{}",
        json!({"result":result,"preview":hash(result.to_string())})
    );
    Ok(())
}

pub fn fork(profile: &Path, data: &Path, independent: bool) -> Result<()> {
    with_write(profile, data, true, |c| {
        if independent {
            let before = Workspace::require(c)?;
            let all = records::local(c, data, START, END)?;
            let own = records::own(c, &before, all.clone())?;
            let batch = begin_batch(c, &random_id()?, "fork", &json!({"previous":before.local}))?;
            for ((kind, day), v) in own {
                exchange::insert(&Item::new(&kind, &day, v, ""), c, batch, &before.local, "")?;
            }
            c.execute("DELETE FROM device_branch_base", [])?;
            for ((k, d), v) in all {
                c.execute(
                    "INSERT INTO device_branch_base VALUES(?,?,?,?)",
                    params![k, d, v.to_string(), records::compact(&k, &v).to_string()],
                )?;
            }
            c.execute("DELETE FROM device_capture", [])?;
        }
        runtime::activate(c, independent)?;
        changed(c, false)
    })
}
