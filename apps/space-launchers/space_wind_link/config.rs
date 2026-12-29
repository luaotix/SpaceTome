//! Only Sources.json in the extracted package is writable. The two external
//! directories are inspected by name only. No IME files are changed.
use super::strict;
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;

const INPUT: &str = "windInputDir";
const INSTALL: &str = "windInputInstallDir";
const LIMIT: u64 = 1024 * 1024;

fn directory(path: &Path) -> Result<()> {
    for dir in path.ancestors() {
        space_storage::checked_dir(dir).context("目录不存在，或包含符号链接或目录联接。")?;
    }
    Ok(())
}

fn local(text: &str) -> Result<PathBuf> {
    let text = text.trim().trim_matches('"').replace('/', "\\");
    let bytes = text.as_bytes();
    ensure!(
        bytes.len() > 3 && bytes[0].is_ascii_alphabetic() && bytes[1..3] == *b":\\",
        "请填写本机完整路径，例如 D:\\WindInput。"
    );
    let drive = [bytes[0] as u16, 58, 92, 0];
    ensure!(
        matches!(unsafe { GetDriveTypeW(drive.as_ptr()) }, 2 | 3),
        "请选择本地磁盘目录。"
    );
    let text = text.trim_end_matches('\\');
    ensure!(
        text.len() > 3
            && text[3..].split('\\').all(|part| !part.trim().is_empty()
                && !part.ends_with(['.', ' '])
                && !part.chars().any(|c| c < ' ' || r#"<>:"|?*"#.contains(c))),
        "请使用完整的文件夹路径，不要包含相对路径。"
    );
    Ok(PathBuf::from(text))
}

pub fn user_root(text: &str) -> Result<PathBuf> {
    let mut path = local(text)?;
    directory(&path)?;
    if path.ends_with("data/stats") {
        path.pop();
        path.pop();
    } else if path.ends_with("data") && path.join("stats").is_dir() {
        path.pop();
    }
    let stats = path.join("data/stats");
    ensure!(
        stats.is_dir(),
        "用户资料目录中没有 data\\stats。请选清风用户目录或其中的 stats 文件夹。"
    );
    directory(&stats)?;
    Ok(path)
}

fn install_root(text: &str) -> Result<PathBuf> {
    let mut path = local(text)?;
    if path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
        && path.is_file()
    {
        space_storage::check_file(&path)?;
        path.pop();
    }
    if path.ends_with("data") && !path.join("data").is_dir() {
        path.pop();
    }
    ensure!(
        path.join("data").is_dir(),
        "安装目录中没有 data 文件夹。可以留空，或选清风程序所在目录。"
    );
    directory(&path.join("data"))?;
    Ok(path)
}

fn read_config(path: &Path) -> Result<Option<Vec<u8>>> {
    let b = space_storage::config::read(path)?;
    ensure!(
        b.as_ref().is_none_or(|v| v.len() as u64 <= LIMIT),
        "来源设置文件过大。"
    );
    Ok(b)
}

pub struct Settings {
    file: PathBuf,
    original: Option<Vec<u8>>,
    values: Value,
}

impl Settings {
    pub fn open(base: &Path) -> Result<Self> {
        let profile = space_storage::installed_profile(base)
            .context("请确认这是已完整解压的当前版本，且只含一份本机资料。")?;
        let folder = profile.join("Config/SpaceData");
        if !space_storage::bundle::active(&profile)? {
            for dir in [&profile.join("Config"), &folder] {
                if !dir.try_exists()? {
                    fs::create_dir(dir)?;
                }
                directory(dir)?;
            }
        }
        let file = folder.join("Sources.json");
        let original = read_config(&file)?;
        let values = match &original {
            Some(raw) => strict::parse(raw, 4).context("原设置格式错误，已保留原文件。")?,
            None => json!({}),
        };
        strict::fields(&values, &[INPUT, INSTALL, "appIcons"])?;
        for key in [INPUT, INSTALL] {
            ensure!(
                values.get(key).is_none_or(Value::is_string),
                "原路径格式错误，已保留原文件。"
            );
        }
        Ok(Self {
            file,
            original,
            values,
        })
    }

    pub fn paths(&self) -> (&str, &str) {
        (
            self.values[INPUT].as_str().unwrap_or(""),
            self.values[INSTALL].as_str().unwrap_or(""),
        )
    }

    pub fn save(&mut self, user: &str, program: &str) -> Result<&'static str> {
        let mut values = self.values.clone();
        let map = values.as_object_mut().unwrap();
        map.remove(INPUT);
        map.remove(INSTALL);
        let message = if user.trim().is_empty() {
            ensure!(program.trim().is_empty(), "请先填写清风用户资料目录。");
            "已清除清风路径。已保存的历史统计仍可查看。"
        } else {
            let input = user_root(user)?;
            if !program.trim().is_empty() {
                map.insert(INSTALL.into(), json!(install_root(program)?));
            }
            map.insert(INPUT.into(), json!(input));
            if input.join("data/stats/meta.toml").is_file() {
                "已保存。打开迹录并按 F5，刷新统计和词频。"
            } else {
                "已保存。暂未发现 meta.toml，请在清风生成统计后刷新迹录。"
            }
        };

        let bytes = serde_json::to_vec_pretty(&values)?;
        ensure!(bytes.len() as u64 <= LIMIT, "来源设置超出大小限制。");
        space_storage::config::write_checked(&self.file, &bytes, self.original.as_deref())
            .context("保存失败，请检查写入权限或重新打开工具。")?;
        self.original = Some(bytes);
        self.values = values;
        Ok(message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn package() -> Result<PathBuf> {
        let root =
            crate::test_output::root().join(format!("wind-{}", space_platform::random_id()?));
        let profile = root.join("Profile");
        fs::create_dir_all(profile.join("Config/SpaceData"))?;
        fs::write(
            profile.join(".space-rust-daily-v1"),
            b"SpaceTome / installed Rust workspace v1\n",
        )?;
        Ok(root)
    }

    #[test]
    fn packed_sources_do_not_recreate_an_old_config_folder() -> Result<()> {
        let root = package()?;
        let p = root.join("Profile");
        fs::write(
            p.join("Config/SpaceData/Sources.json"),
            br#"{"appIcons":{"test":"x"}}"#,
        )?;
        space_storage::bundle::consolidate(&p)?;
        fs::rename(p.join("Config"), p.join("before"))?;
        let input = root.join("synthetic-user");
        fs::create_dir_all(input.join("data/stats"))?;
        Settings::open(&root)?.save(input.to_str().unwrap(), "")?;
        let next = Settings::open(&root)?;
        assert_eq!(next.paths().0, input.to_str().unwrap());
        assert_eq!(next.values["appIcons"]["test"], "x");
        assert!(!p.join("Config").exists());
        Ok(())
    }
    #[test]
    fn save_resolves_roots_keeps_icons_and_never_writes_to_the_ime() -> Result<()> {
        let root = package()?;
        let file = root.join("Profile/Config/SpaceData/Sources.json");
        fs::write(&file, br#"{"appIcons":{"test":"x"}}"#)?;
        let input = root.join("用户 资料");
        let stats = input.join("data/stats");
        let program = root.join("清风程序");
        fs::create_dir_all(&stats)?;
        fs::create_dir_all(program.join("data"))?;
        let exe = program.join("test.exe");
        fs::write(&exe, b"not executable")?;
        let mut settings = Settings::open(&root)?;
        settings.save(&format!("\"{}\"", stats.display()), exe.to_str().unwrap())?;
        assert_eq!(
            Settings::open(&root)?.paths(),
            (input.to_str().unwrap(), program.to_str().unwrap())
        );
        assert_eq!(fs::read_dir(&stats)?.count(), 0);
        assert_eq!(fs::read(exe)?, b"not executable");
        settings.save(input.join("data").to_str().unwrap(), "")?;
        assert!(settings.values.get(INSTALL).is_none());
        settings.save("", "")?;
        assert_eq!(
            Settings::open(&root)?.values,
            json!({"appIcons":{"test":"x"}})
        );
        Ok(())
    }

    #[test]
    fn invalid_input_stale_window_and_corruption_do_not_overwrite_configuration() -> Result<()> {
        let root = package()?;
        let mut settings = Settings::open(&root)?;
        for bad in ["relative", r"\\server\share", "C:\\missing\\..\\file"] {
            assert!(settings.save(bad, "").is_err());
        }
        assert!(settings.save("", "program").is_err());
        assert!(!settings.file.exists());
        fs::write(&settings.file, b"bad")?;
        assert!(settings.save("", "").is_err());
        assert_eq!(fs::read(&settings.file)?, b"bad");
        assert!(Settings::open(&root).is_err());
        Ok(())
    }
}
