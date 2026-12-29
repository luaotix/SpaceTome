//! Legacy v1 uses UTF-16LE text, while user-supplied values contain hex UTF-8.
use super::model::{Bounds, Entry, Group, Launch, Library, Placement, Scheme, Show};
use std::collections::{HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use windows_sys::Win32::Storage::FileSystem::{
    GetFileInformationByHandle, ReplaceFileW, FILE_ATTRIBUTE_REPARSE_POINT,
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
    FILE_SHARE_READ, FILE_SHARE_WRITE,
};

const LIMIT: usize = 200;

fn invalid(s: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, s.to_owned())
}

fn verify_path(path: &Path) -> io::Result<()> {
    for p in path.ancestors() {
        match p.symlink_metadata() {
            Ok(meta) if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 => {
                return Err(invalid("布局目录不能通过联接或符号链接指向其他位置。"))
            }
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

// Keep Trial, Config and Layouts open without delete sharing throughout the
// transaction. Creating one level at a time avoids following a new junction.
fn prepare_directory(dir: &Path) -> io::Result<Vec<fs::File>> {
    let parts: Vec<_> = dir.ancestors().take(3).collect();
    let mut handles = Vec::new();
    for p in parts.into_iter().rev() {
        verify_path(p)?;
        match fs::create_dir(p) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
        let file = OpenOptions::new()
            .access_mode(FILE_READ_ATTRIBUTES)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
            .open(p)?;
        let m = file.metadata()?;
        if !m.is_dir() || m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(invalid("布局目录指向无效位置。"));
        }
        handles.push(file);
    }
    Ok(handles)
}

fn verify(library: &Library) -> io::Result<()> {
    fn valid(s: &str) -> bool {
        s.trim() == s && !s.is_empty() && !s.chars().any(char::is_control)
    }
    let mut ids = HashSet::new();
    let mut enabled = HashSet::new();
    if library.items.len() > LIMIT || (!library.last.is_empty() && !valid(&library.last)) {
        return Err(invalid("方案上限为 200，最近方案编号必须有效。"));
    }
    let mut groups = HashSet::new();
    if library.groups.len() > LIMIT
        || library
            .groups
            .iter()
            .any(|g| !valid(&g.name) || !groups.insert(&g.name))
    {
        return Err(invalid("分组名称无效、重复或超过 200 组。"));
    }
    if library.items.iter().filter(|s| s.login).count() > 1 {
        return Err(invalid("只能选择一套登录布局。"));
    }
    for p in &library.items {
        if p.login && !p.launchable() {
            return Err(invalid("登录方案不能为空或重复包含同一软件。"));
        }
        if !p.group.is_empty() && !groups.contains(&p.group) {
            return Err(invalid("方案所属的分组不存在。"));
        }
        if !valid(&p.id)
            || !ids.insert(&p.id)
            || p.name.trim().is_empty()
            || (!p.front.is_empty() && !valid(&p.front))
            || p.entries.len() > LIMIT
        {
            return Err(invalid("布局名称、编号无效或方案包含 200 个以上的窗口。"));
        }
        let mut windows = HashSet::new();
        for e in &p.entries {
            if e.launch.args.encode_utf16().count() > 1024
                || e.launch.args.chars().any(char::is_control)
            {
                return Err(invalid("启动参数过长或含有控制字符。"));
            }
            if e.placement.edges > 15
                || (e.placement.edges != 0 && !e.placement.precise)
                || (e.placement.auto && !enabled.insert(e.path.to_lowercase()))
            {
                return Err(invalid("贴边设置无效或同一软件重复开启了自动归位。"));
            }
            if !valid(&e.id)
                || !windows.insert(&e.id)
                || e.path.is_empty()
                || e.class.is_empty()
                || !e.bounds.valid()
            {
                return Err(invalid("窗口编号重复、身份不完整或尺寸无效。"));
            }
        }
    }
    Ok(())
}

fn decode(str_hex: &str) -> io::Result<String> {
    let hex_err = || invalid("字符串十六进制编码无效。");
    if !str_hex.is_ascii() || str_hex.len() % 2 != 0 {
        return Err(hex_err());
    }
    let bytes: Vec<_> = (0..str_hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&str_hex[i..i + 2], 16).map_err(|_| hex_err()))
        .collect::<io::Result<_>>()?;
    String::from_utf8(bytes).map_err(|_| hex_err())
}

struct Fields<'a>(HashMap<(String, String), &'a str>);

impl<'a> Fields<'a> {
    fn parse(s: &'a str) -> io::Result<Self> {
        let mut section = String::new();
        let mut rows = HashMap::new();
        for line in s.lines().map(str::trim) {
            if line.is_empty() || line.starts_with([';', '#']) {
                continue;
            }
            if line.starts_with('[') && line.ends_with(']') {
                section = line[1..line.len() - 1].to_ascii_lowercase();
                continue;
            }
            let (k, value) = line
                .split_once('=')
                .ok_or_else(|| invalid("缺少布局字段赋值。"))?;
            if rows
                .insert(
                    (section.clone(), k.trim().to_ascii_lowercase()),
                    value.trim(),
                )
                .is_some()
            {
                return Err(invalid("布局字段重复。"));
            }
        }
        Ok(Fields(rows))
    }

    fn get(&self, section: &str, field: &str) -> io::Result<&str> {
        self.0
            .get(&(section.to_owned(), field.to_owned()))
            .copied()
            .ok_or_else(|| invalid(&format!("布局缺少 {section}.{field}")))
    }

    fn count(&self, section: &str) -> io::Result<usize> {
        self.get(section, "count")?
            .parse::<usize>()
            .ok()
            .filter(|n| *n <= LIMIT)
            .ok_or_else(|| invalid("方案数或窗口数须在 0 至 200 之间。"))
    }
}

fn parse(data: &[u8]) -> io::Result<Library> {
    let text = if let Some(body) = data.strip_prefix(&[0xff, 0xfe]) {
        if body.len() % 2 != 0 {
            return Err(invalid("布局文件被截断。"));
        }
        let units: Vec<u16> = body
            .chunks_exact(2)
            .map(|s| u16::from_le_bytes([s[0], s[1]]))
            .collect();
        String::from_utf16(&units).map_err(|_| invalid("布局文件编码错误。"))?
    } else {
        let body = data.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(data);
        std::str::from_utf8(body)
            .map_err(|_| invalid("布局文件编码错误。"))?
            .to_owned()
    };
    let fields = Fields::parse(&text)?;
    if fields.get("app", "version")? != "1" {
        return Err(invalid("仅支持 v1 窗口布局。"));
    }
    let mut lib = Library {
        last: fields.get("app", "last").unwrap_or("").into(),
        groups: Vec::new(),
        items: Vec::new(),
    };
    if fields.get("groups", "count").is_ok() {
        for i in 1..=fields.count("groups")? {
            let key = format!("group{i}");
            let name = decode(fields.get(&key, "name")?)?;
            let folded = match fields.get(&key, "folded")? {
                "1" => true,
                "0" => false,
                _ => return Err(invalid("分组折叠状态无效。")),
            };
            lib.groups.push(Group { name, folded });
        }
    }
    for i in 1..=fields.count("app")? {
        let p = format!("profile{i}");
        let mut layout = Scheme {
            login: match fields.get(&p, "login").unwrap_or("0") {
                "1" => true,
                "0" => false,
                _ => return Err(invalid("登录开关无效。")),
            },
            id: fields.get(&p, "id")?.into(),
            name: decode(fields.get(&p, "name")?)?,
            group: decode(fields.get(&p, "group").unwrap_or(""))?,
            front: fields.get(&p, "front").unwrap_or("").into(),
            screen: decode(fields.get(&p, "screen")?)?,
            entries: Vec::new(),
        };
        for j in 1..=fields.count(&p)? {
            let w = format!("{p}window{j}");
            let num = |k| {
                fields
                    .get(&w, k)?
                    .parse::<i32>()
                    .map_err(|_| invalid("窗口位置数值无效。"))
            };
            let value = |k| decode(fields.get(&w, k)?);
            let flag = |key| match fields.get(&w, key).unwrap_or("0") {
                "0" => Ok(false),
                "1" => Ok(true),
                _ => Err(invalid("布局开关无效。")),
            };
            layout.entries.push(Entry {
                launch: Launch {
                    show: match fields.get(&w, "show").unwrap_or("normal") {
                        "normal" => Show::Normal,
                        "min" => Show::Minimized,
                        "max" => Show::Maximized,
                        _ => return Err(invalid("启动状态无效。")),
                    },
                    args: decode(fields.get(&w, "args").unwrap_or(""))?,
                },
                placement: Placement {
                    precise: flag("precise")?,
                    auto: flag("auto")?,
                    edges: fields
                        .get(&w, "edges")
                        .unwrap_or("0")
                        .parse()
                        .map_err(|_| invalid("贴边值无效。"))?,
                },
                id: fields.get(&w, "id")?.into(),
                path: value("path")?,
                exe: value("exe")?,
                class: value("class")?,
                title: value("title")?,
                bounds: Bounds {
                    x: num("x")?,
                    y: num("y")?,
                    w: num("w")?,
                    h: num("h")?,
                },
            });
        }
        lib.items.push(layout);
    }
    verify(&lib)?;
    Ok(lib)
}

fn render(lib: &Library) -> io::Result<Vec<u8>> {
    fn hex(value: &str) -> String {
        use std::fmt::Write;
        let mut out = String::new();
        for b in value.bytes() {
            let _ = write!(out, "{b:02X}");
        }
        out
    }
    verify(lib)?;
    let mut text = format!(
        "[App]\r\nVersion=1\r\nCount={}\r\nLast={}\r\n",
        lib.items.len(),
        lib.last
    );
    if !lib.groups.is_empty() {
        text.push_str(&format!("\r\n[Groups]\r\nCount={}\r\n", lib.groups.len()));
        for (i, g) in lib.groups.iter().enumerate() {
            text.push_str(&format!(
                "\r\n[Group{}]\r\nName={}\r\nFolded={}\r\n",
                i + 1,
                hex(&g.name),
                g.folded as u8
            ));
        }
    }
    for (index, p) in lib.items.iter().enumerate() {
        let key = format!("Profile{}", index + 1);
        text.push_str(&format!(
            "\r\n[{key}]\r\nID={}\r\nName={}\r\nFront={}\r\nScreen={}\r\nCount={}\r\n",
            p.id,
            hex(&p.name),
            p.front,
            hex(&p.screen),
            p.entries.len()
        ));
        if p.login {
            text.push_str("Login=1\r\n");
        }
        if !p.group.is_empty() {
            text.push_str(&format!("Group={}\r\n", hex(&p.group)));
        }
        for (j, e) in p.entries.iter().enumerate() {
            let b = e.bounds;
            text.push_str(&format!("\r\n[{key}Window{}]\r\nID={}\r\nPath={}\r\nExe={}\r\nClass={}\r\nTitle={}\r\nX={}\r\nY={}\r\nW={}\r\nH={}\r\n",
                j+1,e.id,hex(&e.path),hex(&e.exe),hex(&e.class),hex(&e.title),b.x,b.y,b.w,b.h));
            if e.launch != Launch::default() {
                let mode = match e.launch.show {
                    Show::Normal => "normal",
                    Show::Minimized => "min",
                    Show::Maximized => "max",
                };
                text.push_str(&format!("Show={mode}\r\nArgs={}\r\n", hex(&e.launch.args)));
            }
            let p = e.placement;
            if p != Placement::default() {
                text.push_str(&format!(
                    "Precise={}\r\nEdges={}\r\nAuto={}\r\n",
                    p.precise as u8, p.edges, p.auto as u8
                ));
            }
        }
    }
    let mut bytes = vec![0xff, 0xfe];
    bytes.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
    Ok(bytes)
}

fn checked_file(path: &Path) -> io::Result<Option<fs::File>> {
    verify_path(path)?;
    match OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
    {
        Ok(file) => {
            let mut info = unsafe { std::mem::zeroed() };
            if unsafe { GetFileInformationByHandle(file.as_raw_handle() as isize, &mut info) } == 0
            {
                return Err(io::Error::last_os_error());
            }
            if info.nNumberOfLinks != 1 || info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
            {
                return Err(invalid("拒绝使用链接指向的布局文件。"));
            }
            Ok(Some(file))
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

fn read(path: &Path) -> io::Result<Option<Vec<u8>>> {
    if space_storage::bundle::contains_path(path)? {
        return space_storage::config::read(path);
    }
    let Some(mut file) = checked_file(path)? else {
        return Ok(None);
    };
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)?;
    Ok(Some(bytes))
}
fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0]).collect()
}

pub struct Store {
    path: PathBuf,
    original: Option<Vec<u8>>,
}

impl Store {
    pub fn open(root: &Path, desktop: bool) -> io::Result<(Self, Library)> {
        let path = root.join("Config").join("SpaceLayout").join(if desktop {
            "SpaceLayout.ini"
        } else {
            "Preview.ini"
        });
        let original = read(&path)?;
        let lib = original
            .as_deref()
            .map(parse)
            .transpose()?
            .unwrap_or_default();
        Ok((Self { path, original }, lib))
    }

    pub fn save(&mut self, lib: &Library) -> io::Result<()> {
        let data = render(lib)?;
        if space_storage::bundle::contains_path(&self.path)? {
            if parse(&data)? != *lib {
                return Err(invalid("布局写入校验失败。"));
            }
            space_storage::config::write_checked(&self.path, &data, self.original.as_deref())?;
            self.original = Some(data);
            return Ok(());
        }
        let dir = self.path.parent().unwrap();
        let _directories = prepare_directory(dir)?;
        if read(&self.path)? != self.original {
            return Err(invalid("布局文件已被其他程序修改，请重新打开工具后再试。"));
        }
        if self.original.as_ref() == Some(&data) {
            return Ok(());
        }
        let tmp = dir.join(format!("{}.tmp", super::model::id()));
        let mut file = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        file.write_all(&data)?;
        file.sync_all()?;
        drop(file);
        let scratch = read(&tmp)?.ok_or_else(|| invalid("布局临时文件已消失。"))?;
        if parse(&scratch)? != *lib {
            return Err(invalid("布局写入校验失败。"));
        }
        if read(&self.path)? != self.original {
            return Err(invalid("检测到同时编辑，已保留原布局和临时文件。"));
        }
        if self.original.is_some() {
            let backup = self.path.with_extension("ini.bak");
            drop(checked_file(&backup)?);
            let ok = unsafe {
                ReplaceFileW(
                    wide(&self.path).as_ptr(),
                    wide(&tmp).as_ptr(),
                    wide(&backup).as_ptr(),
                    0,
                    std::ptr::null(),
                    std::ptr::null(),
                )
            };
            if ok == 0 {
                return Err(io::Error::last_os_error());
            }
        } else {
            // MoveFileW fails on a racing writer rather than replacing its file.
            if unsafe {
                windows_sys::Win32::Storage::FileSystem::MoveFileW(
                    wide(&tmp).as_ptr(),
                    wide(&self.path).as_ptr(),
                )
            } == 0
            {
                return Err(io::Error::last_os_error());
            }
        }
        self.original = Some(data);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const V1:&str="[App]\nVersion=1\nCount=1\nLast=A\n[Profile1]\nID=A\nName=E4B880\nFront=B\nScreen=78\nCount=1\n[Profile1Window1]\nID=B\nPath=433A5C782E657865\nExe=782E657865\nClass=45646974\nTitle=E4B8800A3D\nX=-320\nY=-12\nW=300\nH=240\n";

    #[test]
    fn launch_roundtrip_and_legacy_defaults() {
        let mut lib = parse(V1.as_bytes()).unwrap();
        assert!(!lib.items[0].login);
        assert_eq!(lib.items[0].entries[0].launch, Launch::default());
        lib.items[0].login = true;
        lib.items[0].entries[0].launch = Launch {
            show: Show::Minimized,
            args: r#"--profile "工作 1""#.into(),
        };
        assert_eq!(parse(&render(&lib).unwrap()).unwrap(), lib);
        let mut b = lib.items[0].clone();
        b.id = "two".into();
        lib.items.push(b);
        assert!(render(&lib).is_err());
        lib.items[0].login = false;
        lib.items[1].entries.clear();
        assert!(render(&lib).is_err());
    }
    #[test]
    fn whole_scheme_rules_and_groups_round_trip() {
        let mut lib = parse(V1.as_bytes()).unwrap();
        lib.groups.push(Group {
            name: "写作".into(),
            folded: true,
        });
        lib.items[0].group = "写作".into();
        let mut other = lib.items[0].clone();
        other.id = "second".into();
        let mut extra = other.entries[0].clone();
        extra.id = "new".into();
        extra.path = "other".into();
        other.entries.push(extra);
        lib.items.push(other);
        lib.set_auto(0, true).unwrap();
        assert_eq!(lib.set_auto(1, true).unwrap_err().len(), 1);
        assert!(!lib.items[1].enabled());
        lib.set_auto(0, false).unwrap();
        lib.set_auto(1, true).unwrap();
        assert_eq!(lib.auto().count(), 2);
        assert_eq!(parse(&render(&lib).unwrap()).unwrap(), lib);
        lib.items[1].entries[1].placement.auto = false;
        let mut old = parse(&render(&lib).unwrap()).unwrap();
        assert!(old.items[1].mixed());
        old.set_auto(1, false).unwrap();
        old.items[1].entries[1].path = old.items[1].entries[0].path.to_uppercase();
        assert!(old.set_auto(1, true).is_err());
        assert_eq!(old.auto().count(), 0);
    }
    #[test]
    fn old_entries_are_opt_out_and_auto_is_unique() {
        let mut lib = parse(V1.as_bytes()).unwrap();
        assert_eq!(lib.auto().count(), 0);
        let e = &mut lib.items[0].entries[0];
        assert_eq!(e.placement, Placement::default());
        e.placement = Placement {
            precise: true,
            edges: 14,
            auto: true,
        };
        assert_eq!(parse(&render(&lib).unwrap()).unwrap(), lib);
        let mut other = lib.items[0].clone();
        other.id = "test".into();
        other.entries[0].path = other.entries[0].path.to_lowercase();
        lib.items.push(other);
        assert!(render(&lib).is_err());
        for extra in ["Auto=yes", "Edges=17", "Precise=2", "Edges=4"] {
            assert!(parse(format!("{V1}{extra}\n").as_bytes()).is_err());
        }
    }
    #[test]
    fn v1_unicode_limits_and_corruption() {
        let mut lib = parse(V1.as_bytes()).unwrap();
        assert_eq!(lib.items[0].name, "一");
        let e = &mut lib.items[0].entries[0];
        assert_eq!((&e.title, e.bounds.x), (&String::from("一\n="), -320));
        e.title = "工具 🪟\r\n=说明".into();
        let example = e.clone();
        lib.items[0].entries = (1..=200)
            .map(|n| Entry {
                id: n.to_string(),
                ..example.clone()
            })
            .collect();
        assert_eq!(parse(&render(&lib).unwrap()).unwrap(), lib);
        lib.items[0].entries.push(example);
        assert!(render(&lib).is_err());
        for (k, v) in [
            ("Class=45646974", "Class=XX"),
            ("Count=1", "Count=201"),
            ("H=240", "H=0"),
            ("Version=1", "Version=2"),
        ] {
            assert!(parse(V1.replace(k, v).as_bytes()).is_err());
        }
    }

    #[test]
    fn packed_layout_conflicts_only_with_a_layout_change() -> io::Result<()> {
        let root = std::env::current_exe()?
            .parent()
            .unwrap()
            .join(super::super::model::id());
        let path = root.join("Config/SpaceLayout/SpaceLayout.ini");
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(&path, V1.as_bytes())?;
        space_storage::bundle::consolidate(&root)?;
        fs::rename(root.join("Config"), root.join("before"))?;
        let (mut first, mut lib) = Store::open(&root, true)?;
        let (mut old, original) = Store::open(&root, true)?;
        space_storage::config::write(&root.join("Config/SpaceClip.json"), b"{}")?;
        lib.items[0].name = "合并设置中的布局".into();
        first.save(&lib)?;
        assert!(old.save(&original).is_err());
        assert_eq!(Store::open(&root, true)?.1, lib);
        assert_eq!(
            read(&path.with_extension("ini.bak"))?.unwrap(),
            V1.as_bytes()
        );
        assert!(!root.join("Config").exists());
        fs::remove_dir_all(root)
    }
    #[test]
    fn isolated_mode_backup_and_conflict() {
        let root = std::env::current_exe()
            .unwrap()
            .parent()
            .unwrap()
            .join(super::super::model::id());
        let (mut store, _) = Store::open(&root, false).unwrap();
        let mut lib = parse(V1.as_bytes()).unwrap();
        store.save(&lib).unwrap();
        let bytes = fs::read(&store.path).unwrap();
        lib.items[0].name = "新名称".into();
        store.save(&lib).unwrap();
        assert_eq!(
            fs::read(store.path.with_extension("ini.bak")).unwrap(),
            bytes
        );
        assert!(Store::open(&root, true).unwrap().1.items.is_empty());
        let linked = store.path.with_file_name("SpaceLayout.ini");
        match fs::hard_link(&store.path, &linked) {
            Ok(()) => {
                assert!(Store::open(&root, true).is_err());
                assert!(store.save(&lib).is_err());
                fs::remove_file(linked).unwrap();
            }
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::PermissionDenied | io::ErrorKind::Unsupported
                ) =>
            {
                eprintln!("当前文件系统禁止创建测试硬链接，跳过硬链接分支。{e}");
            }
            Err(e) => panic!("{e}"),
        }
        fs::write(&store.path, b"changed").unwrap();
        assert!(store.save(&lib).is_err());
        assert_eq!(fs::read(&store.path).unwrap(), b"changed");
        fs::remove_file(store.path.with_extension("ini.bak")).unwrap();
        fs::remove_file(&store.path).unwrap();
        fs::remove_dir(store.path.parent().unwrap()).unwrap();
        fs::remove_dir(root.join("Config")).unwrap();
        fs::remove_dir(root).unwrap();
    }
}
