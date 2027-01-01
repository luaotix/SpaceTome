//! Explicit setup check only. Compare normalized days without changing either
//! database, making a settings file or triggering the collector.
use super::*;

type History = BTreeMap<Key, BTreeSet<String>>;

fn history(data: &Path) -> Result<History> {
    let mut out = History::new();
    let file = operations::main_file(data)?;
    if !file.try_exists()? {
        return Ok(out);
    }
    space_storage::check_file(&file)?;
    {
        let mut db = db::open(&file, false, false)?;
        let c = db.transaction()?;
        let mut stmt = c.prepare("SELECT day,body FROM activity_days WHERE source='windinput'")?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            let v: Value = serde_json::from_str(&row.get::<_, String>(1)?)?;
            out.entry((WIND.into(), row.get(0)?))
                .or_default()
                .insert(digest(WIND, &v));
        }
        if enabled(&c)? {
            let mut stmt = c.prepare(
                "SELECT kind,day,digest FROM device_current WHERE kind IN ('windinput','words')",
            )?;
            let mut rows = stmt.query([])?;
            while let Some(row) = rows.next()? {
                out.entry((row.get(0)?, row.get(1)?))
                    .or_default()
                    .insert(row.get(2)?);
            }
        }
    }
    for (k, v) in records::word_rows(data, START, END)?.0 {
        out.entry(k).or_default().insert(digest(WORDS, &v));
    }
    Ok(out)
}

fn compare(history: &History, rows: Rows) -> String {
    let Some(((_, lo), _)) = rows.first_key_value() else {
        return "未发现按日记录".into();
    };
    let hi = &rows.last_key_value().unwrap().0 .1;
    let mut equal = 0;
    let mut other = 0;
    for (key, value) in &rows {
        if let Some(saved) = history.get(key) {
            if saved.contains(&digest(&key.0, value)) {
                equal += 1;
            } else {
                other += 1;
            }
        }
    }
    let range = if lo == hi {
        window::date(lo)
    } else {
        format!("{}至{}", window::date(lo), window::date(hi))
    };
    format!(
        "{range}，相同 {} 天，重叠有差异 {} 天",
        space_core::grouped(equal),
        space_core::grouped(other)
    )
}
pub fn check_wind(data: &Path, input: &Path) -> Result<String> {
    ensure!(input.is_absolute(), "请输入完整资料路径");
    space_storage::checked_dir(input)?;
    let history = history(data)?;
    let month = (|| -> Result<String> {
        let mut incoming = Rows::new();
        for v in wind::inspect(input)? {
            records::put(&mut incoming, WIND, v, START, END)?;
        }
        Ok(compare(&history, incoming))
    })()
    .unwrap_or_else(|_| "月报无法完整读取，请核对清风目录和版本".into());
    let terms = (|| -> Result<String> {
        let file = paths::database(
            &paths::at(input, &["extension-data", "daily-wordcloud"])?,
            "words.sqlite3",
        )?;
        if !file.try_exists()? {
            return Ok("未找到词频库，原有历史保留".into());
        }
        space_storage::check_file(&file)?;
        let mut message = String::new();
        words::with_input(&file, |c| {
            ensure!(
                c.prepare("SELECT 1 FROM sqlite_schema WHERE type='table' AND name='daily_words'")?
                    .exists([])?,
                "没有词频统计表"
            );
            message = compare(&history, records::read_words(&c, START, END)?);
            Ok(())
        })?;
        Ok(message)
    })()
    .unwrap_or_else(|_| "词频库被占用或无法读取，请稍后重试".into());
    Ok(format!("月报    {month}\r\n词频    {terms}\r\n仅检查，未改动资料。重叠有差异时，请打开「SpaceTransfer.exe」核对。"))
}
