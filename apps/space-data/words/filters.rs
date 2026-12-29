//! Only a deliberate selection opens dictionaries. Never put paths, names or
//! vocabulary in the word database, responses with statistics, or device files.
use super::*;
use sha2::{Digest, Sha256};
use space_storage::config;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

type Catalog = BTreeMap<String, (String, PathBuf)>;
type Words = HashSet<[u8; 32]>;
const LIMIT: u64 = 128 * 1024 * 1024;
const MAX_SELECTED: usize = 256;
fn preferences(profile: &Path) -> Result<PathBuf> {
    at(profile, &["Config", "SpaceData", "word-filters.json"])
}
fn selection(bytes: Option<&[u8]>) -> Result<Vec<String>> {
    let ids: Vec<String> = serde_json::from_slice(bytes.unwrap_or(b"[]"))?;
    ensure!(
        ids.len() <= MAX_SELECTED
            && ids
                .iter()
                .all(|id| id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit()))
            && ids.iter().collect::<HashSet<_>>().len() == ids.len(),
        "词库选择无效"
    );
    Ok(ids)
}
fn catalog(profile: &Path) -> Result<Catalog> {
    let root = Settings::new(profile)?.input()?;
    let data = at(&root, &["data"])?;
    let mut files = Catalog::new();
    if !data.try_exists()? {
        return Ok(files);
    }
    // A bad entry cannot hide unrelated dictionaries. Omitted selections are
    // still rejected by compile(), before any terms are returned.
    let mut add = |key: String, label: String, candidate: Result<PathBuf>| -> Result<()> {
        let Ok(path) = candidate else { return Ok(()) };
        if space_storage::check_file(&path).is_err() {
            return Ok(());
        }
        let id = format!("{:x}", Sha256::digest(key.as_bytes()));
        files.insert(id, (label, path));
        ensure!(files.len() <= 4096, "词库数量过多");
        Ok(())
    };
    for entry in fs::read_dir(&data)?.flatten() {
        let Ok(domain) = entry.file_name().into_string() else {
            continue;
        };
        if !entry.file_type().is_ok_and(|t| t.is_dir()) || !paths::name_ok(&domain) {
            continue;
        }
        let Ok(folder) = at(&data, &[&domain]) else {
            continue;
        };
        add(
            format!("{domain}/user.dict.yaml"),
            format!("{domain} · 用户词库"),
            at(&folder, &["user.dict.yaml"]),
        )?;
        let Ok(dir) = at(&folder, &["dicts"]) else {
            continue;
        };
        if !dir.is_dir() {
            continue;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for file in entries.flatten() {
            let Ok(name) = file.file_name().into_string() else {
                continue;
            };
            let Some(label) = name.strip_suffix(".dict.yaml") else {
                continue;
            };
            if label.trim().is_empty() || !paths::name_ok(&name) {
                continue;
            }
            add(
                format!("{domain}/dicts/{name}"),
                format!("{domain} · {label}"),
                at(&dir, &[&name]),
            )?;
        }
    }
    Ok(files)
}

fn parse(bytes: &[u8], words: &mut Words) -> Result<()> {
    let mut lines = paths::text(&bytes)?.lines();
    let mut cols = None;
    let mut listing = false;
    let mut found = false;
    for line in lines.by_ref() {
        let field = line.split('#').next().unwrap().trim();
        if field.is_empty() {
            continue;
        }
        if field == "..." {
            found = true;
            break;
        }
        if let Some(rest) = field.strip_prefix("columns:") {
            let value = rest.trim();
            listing = value.is_empty();
            cols = Some(if listing {
                vec![]
            } else {
                value
                    .trim_matches(['[', ']'])
                    .split(',')
                    .collect::<Vec<_>>()
            });
        } else if listing && field.starts_with("- ") {
            cols.as_mut().unwrap().push(&field[2..]);
        } else {
            listing = false;
        }
    }
    ensure!(found, "词典头不完整");
    let index = if let Some(columns) = cols {
        columns
            .iter()
            .position(|s| s.trim_matches([' ', '\'', '"']) == "text")
            .context("无文字列")?
    } else {
        0
    };
    for word in lines
        .filter(|s| !s.trim_start().starts_with('#'))
        .filter_map(|s| s.split('\t').nth(index))
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        words.insert(Sha256::digest(word.as_bytes()).into());
        ensure!(words.len() <= 2_000_000, "屏蔽词条过多");
    }
    Ok(())
}

struct Compiled {
    count: usize,
    words: Words,
}
fn compile(profile: &Path, ids: &[String]) -> Result<Compiled> {
    let mut words = Words::new();
    if !ids.is_empty() {
        let files = catalog(profile)?;
        let mut remaining = LIMIT;
        for id in ids {
            let (_, path) = files.get(id).context("词库不可用")?;
            let bytes = paths::read(path, remaining)?;
            remaining -= bytes.len() as u64;
            parse(&bytes, &mut words)?;
        }
    }
    Ok(Compiled {
        count: ids.len(),
        words,
    })
}
// Cache only a successful compilation. A read conflict hides these terms,
// but the next request can retry without a timer or a settings change.
#[derive(Default, Clone)]
pub struct Filters(Arc<Mutex<Option<Compiled>>>);
impl Filters {
    pub fn choices(&self, profile: &Path) -> Result<Value> {
        let _lock = self.0.lock().map_err(|_| anyhow::anyhow!("筛选器不可用"))?;
        let selected = selection(config::read(&preferences(profile)?)?.as_deref())?;
        let files = catalog(profile);
        let unavailable = files.is_err();
        let mut items: Vec<_> = files
            .unwrap_or_default()
            .into_iter()
            .map(|(id, (name, _))| json!({"id":id,"name":name,"checked":selected.contains(&id)}))
            .collect();
        items.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
        let missing = selected.len() - items.iter().filter(|v| v["checked"] == true).count();
        Ok(json!({"items":items,"missing":missing,"unavailable":unavailable}))
    }
    pub fn save(&self, profile: &Path, bytes: &[u8]) -> Result<()> {
        let mut state = self.0.lock().map_err(|_| anyhow::anyhow!("筛选器不可用"))?;
        let ids = selection(Some(bytes))?;
        let file = preferences(profile)?;
        let prior = config::read(&file)?;
        let next = compile(profile, &ids)?;
        if !ids.is_empty() || prior.is_some() {
            if !space_storage::bundle::active(profile)? {
                fs::create_dir_all(file.parent().unwrap())?;
            }
            config::write_checked(&file, &serde_json::to_vec(&ids)?, prior.as_deref())?;
        }
        *state = Some(next);
        Ok(())
    }
    pub fn invalidate(&self) {
        if let Ok(mut cache) = self.0.lock() {
            *cache = None;
        }
    }
    pub fn apply(&self, profile: &Path, data: &mut Value) -> Result<()> {
        let mut state = self.0.lock().map_err(|_| anyhow::anyhow!("筛选器不可用"))?;
        if state.is_none() {
            let load = || -> Result<_> {
                let ids = selection(config::read(&preferences(profile)?)?.as_deref())?;
                compile(profile, &ids)
            };
            *state = load().ok();
        }
        let Some(active) = state.as_ref() else {
            data["terms"] = json!([]);
            data["filterUnavailable"] = json!(true);
            return Ok(());
        };
        if active.count == 0 {
            return Ok(());
        }
        data["filterCount"] = json!(active.count);
        let rows = data["terms"].as_array_mut().context("词频缺失")?;
        let mut chars = HashSet::new();
        let mut hits = 0u64;
        let kinds = rows.len();
        for row in rows.iter() {
            let word = row[0].as_str().context("词条无效")?;
            chars.extend(word.chars());
            hits = hits
                .checked_add(row[1].as_u64().context("词频无效")?)
                .context("词频溢出")?;
        }
        rows.retain(|row| {
            let hash: [u8; 32] = Sha256::digest(row[0].as_str().unwrap().as_bytes()).into();
            !active.words.contains(&hash)
        });
        data["totals"] = json!({"hits":hits,"charKinds":chars.len(),"kinds":kinds});
        Ok(())
    }
}
