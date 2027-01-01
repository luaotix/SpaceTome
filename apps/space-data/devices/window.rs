//! Interactive commands are intentionally unavailable via the dashboard HTTP
//! server. This window is a short lived child in the installed program folder.
use super::*;
use space_core::grouped;
#[path = "window/task.rs"]
mod task;
use std::{
    mem::{size_of, zeroed},
    ptr::null,
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{Controls::Dialogs::*, HiDpi::GetDpiForSystem, WindowsAndMessaging::*},
};
const CLASS: &str = "SpaceTransfer.Window";
const TITLE: &str = "迹录数据迁移 · SpaceTransfer";
const MSG_ACTION: u32 = WM_APP + 22;
const HEADER: i32 = 101;
const FROM: i32 = 102;
const TO: i32 = 103;
const LOCATION: i32 = 104;
const LIST: i32 = 105;
const INFO: i32 = 106;
const HINT: i32 = 107;
const EXPORT: i32 = 201;
const IMPORT: i32 = 202;
const LOG: i32 = 203;
const ISSUES: i32 = 204;
const PREPARE: i32 = 205;
const BROWSE: i32 = 206;
const REVIEW: i32 = 207;
const APPLY: i32 = 208;
const NAME: i32 = 209;
const CANCEL: i32 = 210;
const INPUT: i32 = 108;
const ACTION: i32 = 109;
const QUICK: i32 = 211;
const OPEN_NOTES: i32 = 212;
const SETTINGS: i32 = 213;

pub(super) fn date(value: &str) -> String {
    chrono::NaiveDate::parse_from_str(value, "%Y-%m-%d")
        .map(|d| d.format("%Y年%-m月%-d日").to_string())
        .unwrap_or_default()
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
unsafe fn get(h: HWND, id: i32) -> String {
    let wnd = GetDlgItem(h, id);
    let mut s = vec![0u16; GetWindowTextLengthW(wnd) as usize + 1];
    let n = GetWindowTextW(wnd, s.as_mut_ptr(), s.len() as i32);
    String::from_utf16_lossy(&s[..n as usize])
        .trim()
        .to_string()
}
unsafe fn set(h: HWND, id: i32, text: &str) {
    SetWindowTextW(GetDlgItem(h, id), wide(text).as_ptr());
}
unsafe fn ask(h: HWND, s: &str) -> bool {
    MessageBoxW(
        h,
        wide(s).as_ptr(),
        wide(TITLE).as_ptr(),
        MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
    ) == IDYES
}
unsafe fn message(h: HWND, s: &str) {
    MessageBoxW(
        h,
        wide(s).as_ptr(),
        wide(TITLE).as_ptr(),
        MB_OK | MB_ICONINFORMATION,
    );
}
unsafe fn choose(h: HWND, save: bool, initial: &str) -> Option<String> {
    let mut file = vec![0u16; 32768];
    for (slot, c) in file.iter_mut().zip(initial.encode_utf16().take(32766)) {
        *slot = c;
    }
    let mut pick: OPENFILENAMEW = zeroed();
    let filter = wide("迹录迁移文件 (*.jilu)\0*.jilu\0");
    let ext = wide("jilu");
    pick.lStructSize = size_of::<OPENFILENAMEW>() as u32;
    pick.hwndOwner = h;
    pick.lpstrFile = file.as_mut_ptr();
    pick.nMaxFile = file.len() as u32;
    pick.lpstrFilter = filter.as_ptr();
    pick.lpstrDefExt = ext.as_ptr();
    pick.Flags = OFN_NOCHANGEDIR
        | OFN_PATHMUSTEXIST
        | OFN_EXPLORER
        | if save { 0 } else { OFN_FILEMUSTEXIST };
    let ok = if save {
        GetSaveFileNameW(&mut pick)
    } else {
        GetOpenFileNameW(&mut pick)
    };
    (ok != 0).then(|| {
        String::from_utf16_lossy(&file[..file.iter().position(|&c| c == 0).unwrap_or(file.len())])
    })
}

unsafe extern "system" fn proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    use space_platform::form::{self, Label};
    if msg == space_storage::fixture::FRAME {
        return space_storage::fixture::paint(h, space_theme::Module::Tools, w);
    }
    if let Some(result) = form::handle(h, msg, w, l, |id| match id {
        HEADER => Label::Heading,
        HINT => Label::Muted,
        _ => Label::Normal,
    }) {
        return result;
    }
    match msg {
        WM_COMMAND | WM_CLOSE if task::busy(h) => 0,
        WM_COMMAND => {
            let id = (w & 0xffff) as i32;
            if w >> 16 == 0 || matches!(id, LIST | ACTION) {
                PostMessageW(h, MSG_ACTION, id as usize, (w >> 16) as isize);
            }
            0
        }
        WM_CLOSE => {
            // The owner destroys the window after the loop, including on
            // initialization errors. Cleanup must not post a second WM_QUIT.
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(h, msg, w, l),
    }
}
enum Outcome {
    Done,
    Cancelled,
}

pub fn open(profile: &Path, data: &Path) -> Result<()> {
    match unsafe { run(profile, data) } {
        Ok(Outcome::Done) => Ok(()),
        // Return from run first so cancellation also releases all UI resources.
        Ok(Outcome::Cancelled) => std::process::exit(3),
        Err(e) => {
            let text = if e.is::<runtime::CompletedBeforeRestoreFailure>() {
                format!("{e:#}")
            } else {
                format!("未能打开迁移工具。\n{e:#}")
            };
            unsafe {
                MessageBoxW(
                    0,
                    wide(&text).as_ptr(),
                    wide(TITLE).as_ptr(),
                    MB_OK | MB_ICONWARNING,
                );
            }
            Err(e)
        }
    }
}

unsafe fn run(profile: &Path, data: &Path) -> Result<Outcome> {
    SetProcessDPIAware();
    let instance = GetModuleHandleW(null());
    let _com = space_platform::com::Apartment::new();
    let class = wide(CLASS);
    let (first, moved) = {
        let c = db::open(&operations::main_file(data)?, false, false)?;
        let w = Workspace::require(&c)?;
        ensure!(
            w.devices[&w.local].edition == space_core::EDITION,
            "程序与本机资料不匹配，请使用相应的桌面程序。"
        );
        runtime::first_state(&c)?
    };
    ensure!(!first, "请先手动运行一次 SpaceTome，再打开数据迁移工具。");
    let guard = paths::at(profile, &["Runtime", "transfer.lock"])?;
    let Ok(_lock) = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .share_mode(0)
        .open(&guard)
    else {
        let mut existing = 0;
        let expected = std::env::current_exe()?;
        loop {
            existing = FindWindowExW(0, existing, wide(CLASS).as_ptr(), null());
            if existing == 0 {
                break;
            }
            let mut pid = 0;
            if GetWindowThreadProcessId(existing, &mut pid) != 0
                && space_platform::process::image(pid).as_deref() == Some(expected.as_path())
            {
                space_platform::activation::external(existing, || true);
                break;
            }
        }
        return Ok(Outcome::Done);
    };
    let wc = WNDCLASSW {
        lpfnWndProc: Some(proc),
        hInstance: instance,
        hCursor: LoadCursorW(0, IDC_ARROW),
        lpszClassName: class.as_ptr(),
        ..zeroed()
    };
    let _class = space_platform::window::WindowClass::register(&wc).context("无法注册迁移窗口")?;
    let mut work: RECT = zeroed();
    ensure!(
        SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut work as *mut RECT).cast(), 0) != 0,
        "无法确定可用桌面"
    );
    let dpi = (GetDpiForSystem() as i32)
        .min((work.right - work.left - 24) * 96 / 718)
        .min((work.bottom - work.top - 74) * 96 / 591)
        .max(64);
    let px = |v: i32| (v * dpi + 48) / 96;
    let style = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: px(704),
        bottom: px(586),
    };
    AdjustWindowRectEx(&mut rect, style, 0, 0);
    let (width, height) = (rect.right - rect.left, rect.bottom - rect.top);
    let h = CreateWindowExW(
        0,
        class.as_ptr(),
        wide(TITLE).as_ptr(),
        style,
        (work.left + work.right - width) / 2,
        (work.top + work.bottom - height) / 2,
        width,
        height,
        0,
        0,
        instance,
        null(),
    );
    ensure!(h != 0, "无法创建迁移窗口");
    let font = |n, w| {
        CreateFontW(
            -px(n),
            0,
            0,
            0,
            w,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            0,
            0,
            CLEARTYPE_QUALITY as u32,
            0,
            wide("Microsoft YaHei UI").as_ptr(),
        )
    };
    let fonts = [font(15, 400), font(16, 600), font(22, 600)]
        .map(|f| space_platform::gdi::Object::from_raw(f));
    let _window = space_platform::window::Window::from_raw(h);
    let _appearance = space_storage::theme::form(profile, h, space_theme::Module::Tools);
    let [main, strong, title] = fonts.each_ref().map(|font| font.raw());
    ensure!(fonts.iter().all(|font| font.raw() != 0), "无法创建窗口字体");
    let add = |cls: &str, name: &str, id: i32, style: u32, x, y, w, b, f| -> Result<HWND> {
        let ctrl = CreateWindowExW(
            0,
            wide(cls).as_ptr(),
            wide(name).as_ptr(),
            WS_VISIBLE
                | WS_CHILD
                | style
                | match cls {
                    "STATIC" => 0,
                    "BUTTON" => WS_TABSTOP | BS_OWNERDRAW as u32,
                    _ => WS_TABSTOP,
                },
            px(x),
            px(y),
            px(w),
            px(b),
            h,
            id as isize,
            instance,
            null(),
        );
        ensure!(ctrl != 0, "无法创建控件 {id}");
        SendMessageW(ctrl, WM_SETFONT, f as usize, 1);
        Ok(ctrl)
    };
    add("STATIC", "迹录数据迁移", HEADER, 0, 22, 16, 398, 34, title)?;
    for (i, id, label) in [
        (0, QUICK, "打开迹录"),
        (1, OPEN_NOTES, "便笺"),
        (2, SETTINGS, "清风关联"),
    ] {
        add("BUTTON", label, id, 0, 399 + 96 * i, 14, 90, 34, main)?;
    }
    for (i, id, label) in [
        (0, EXPORT, "导出本机"),
        (1, IMPORT, "导入文件"),
        (2, LOG, "记录与撤销"),
        (3, ISSUES, "待确认"),
        (4, PREPARE, "新电脑"),
    ] {
        add("BUTTON", label, id, 0, 22 + 133 * i, 60, 127, 40, strong)?;
    }
    add("STATIC", "", INFO, 0, 23, 114, 660, 49, main)?;
    let edit = WS_BORDER | ES_AUTOHSCROLL as u32;
    add("EDIT", "", LOCATION, edit, 22, 164, 555, 33, main)?;
    add("BUTTON", "浏览…", BROWSE, 0, 587, 163, 95, 35, main)?;
    add("STATIC", "日期范围", 306, 0, 23, 211, 77, 25, main)?;
    add("EDIT", "", FROM, edit, 101, 206, 124, 32, main)?;
    add("STATIC", "至", 307, 0, 237, 211, 24, 25, main)?;
    add("EDIT", "", TO, edit, 266, 206, 124, 32, main)?;
    add(
        "STATIC",
        "留空导出全部，日期用 YYYY-MM-DD",
        308,
        0,
        402,
        211,
        280,
        26,
        main,
    )?;
    let list = add(
        "LISTBOX",
        "",
        LIST,
        WS_BORDER | WS_VSCROLL | WS_HSCROLL | LBS_NOTIFY as u32 | LBS_NOINTEGRALHEIGHT as u32,
        22,
        246,
        660,
        169,
        main,
    )?;
    SendMessageW(list, LB_SETHORIZONTALEXTENT, px(1400) as usize, 0);
    add(
        "COMBOBOX",
        "",
        ACTION,
        WS_VSCROLL | CBS_DROPDOWNLIST as u32,
        22,
        426,
        304,
        218,
        main,
    )?;
    add("EDIT", "", INPUT, edit, 334, 426, 348, 33, main)?;
    add("STATIC", "", HINT, 0, 23, 468, 660, 50, main)?;
    add("BUTTON", "设备名称", NAME, 0, 22, 528, 109, 39, main)?;
    add("BUTTON", "查看详情", REVIEW, 0, 241, 528, 131, 39, main)?;
    add(
        "BUTTON",
        "确认",
        APPLY,
        BS_DEFPUSHBUTTON as u32,
        382,
        528,
        166,
        39,
        strong,
    )?;
    add("BUTTON", "关闭", CANCEL, 0, 558, 528, 124, 39, main)?;
    if moved {
        let reply=MessageBoxW(h,wide("检测到资料复制到了另一台电脑。\n\n选“是”继续使用原来的设备身份（整机迁移）。\n选“否”为这台电脑建立独立身份，保留已有历史。\n选“取消”先退出。").as_ptr(),wide(TITLE).as_ptr(),MB_YESNOCANCEL|MB_ICONQUESTION|MB_DEFBUTTON3);
        if reply == IDCANCEL {
            return Ok(Outcome::Cancelled);
        }
        ensure!(matches!(reply, IDYES | IDNO), "未能确认设备身份");
        set(h, HEADER, "核对设备身份");
        set(h, INFO, "正在确认这台电脑的设备身份，请等待处理完成。");
        space_platform::activation::present(
            h,
            space_platform::activation::Focus::Managed,
            false,
            || true,
        );
        task::run(h, "正在准备设备身份…", |progress| {
            runtime::offline(profile, progress, || {
                progress("常驻服务已暂停，正在更新设备身份…");
                operations::fork(profile, data, reply == IDNO)
            })
        })?;
    }
    let mut screen = Screen::new(profile, data, h)?;
    if !space_platform::activation::visible(h) {
        space_platform::activation::present(
            h,
            space_platform::activation::Focus::Managed,
            false,
            || true,
        );
    }
    UpdateWindow(h);
    let mut msg: MSG = zeroed();
    while GetMessageW(&mut msg, 0, 0, 0) > 0 {
        if msg.hwnd == h && msg.message == MSG_ACTION {
            if let Err(e) = screen.event(msg.wParam as i32, msg.lParam as u32) {
                if e.is::<runtime::CompletedBeforeRestoreFailure>() {
                    set(h, HINT, &e.to_string());
                } else {
                    set(h, HINT, &format!("操作未完成。{e}"));
                }
                if format!("{e:#}").chars().count() > 62 {
                    message(h, &format!("{e:#}"));
                }
            }
        } else if msg.message == WM_KEYDOWN && msg.wParam == 27 {
            break;
        } else if IsDialogMessageW(h, &msg) == 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    Ok(Outcome::Done)
}

struct Screen<'a> {
    h: HWND,
    profile: &'a Path,
    data: &'a Path,
    tab: i32,
    report: Value,
    preview: Option<(String, String)>,
    options: Vec<String>,
    selected: Option<Value>,
}
impl<'a> Screen<'a> {
    unsafe fn new(profile: &'a Path, data: &'a Path, h: HWND) -> Result<Self> {
        let mut s = Self {
            h,
            profile,
            data,
            tab: 0,
            report: Value::Null,
            preview: None,
            options: vec![],
            selected: None,
        };
        s.switch(IMPORT)?;
        Ok(s)
    }
    unsafe fn offline<T: Send>(
        &self,
        label: &'static str,
        job: impl FnOnce(&Path, &Path, &dyn Fn(&'static str)) -> Result<T> + Send,
    ) -> Result<T> {
        let (profile, data) = (self.profile, self.data);
        task::run(self.h, "正在检查常驻程序…", |progress| {
            runtime::offline(profile, progress, || {
                progress(label);
                job(profile, data, progress)
            })
        })
    }
    unsafe fn show(&self, id: i32, on: bool) {
        ShowWindow(GetDlgItem(self.h, id), if on { SW_SHOW } else { SW_HIDE });
    }
    unsafe fn list(&self, line: &str) {
        SendDlgItemMessageW(self.h, LIST, LB_ADDSTRING, 0, wide(line).as_ptr() as isize);
    }
    unsafe fn clear(&self) {
        SendDlgItemMessageW(self.h, LIST, LB_RESETCONTENT, 0, 0);
    }
    unsafe fn selected_index(&self) -> Option<usize> {
        usize::try_from(SendDlgItemMessageW(self.h, LIST, LB_GETCURSEL, 0, 0)).ok()
    }
    unsafe fn select_first(&mut self) -> Result<()> {
        SendDlgItemMessageW(self.h, LIST, LB_SETCURSEL, 0, 0);
        self.on_select()
    }
    unsafe fn switch(&mut self, tab: i32) -> Result<()> {
        self.tab = tab;
        self.preview = None;
        self.selected = None;
        self.clear();
        let h = self.h;
        let loc = matches!(tab, EXPORT | IMPORT | PREPARE);
        for id in [LOCATION, BROWSE] {
            self.show(id, loc);
        }
        for id in [FROM, TO, 306, 307, 308] {
            self.show(id, tab == EXPORT);
        }
        self.show(ACTION, tab == ISSUES);
        self.show(INPUT, tab == ISSUES || tab == NAME);
        self.show(REVIEW, !matches!(tab, NAME | PREPARE));
        self.show(APPLY, true);
        let data = self.data;
        let (w, report) = task::run(h, "正在读取设备资料…", |_| {
            let db = db::open(&operations::main_file(data)?, false, false)?;
            let w = Workspace::require(&db)?;
            let report = match tab {
                LOG => exchange::journal(&db)?,
                ISSUES => operations::report(&db, data)?,
                _ => Value::Null,
            };
            Ok((w, report))
        })?;
        self.report = report;
        set(
            h,
            HEADER,
            &format!(
                "{}  ·  {}",
                w.devices[&w.local].label,
                match tab {
                    EXPORT => "导出",
                    IMPORT => "导入",
                    LOG => "迁移记录",
                    ISSUES => "待确认",
                    NAME => "设备",
                    _ => "新电脑",
                }
            ),
        );
        set(h, LOCATION, "");
        set(h, INPUT, "");
        set(h, HINT, "");
        set(h, REVIEW, "查看详情");
        set(h, BROWSE, "浏览…");
        match tab {
            EXPORT => {
                set(h,INFO,"只导出本机的迹录统计，默认包括所有日期。\r\n文件可能含应用名称和原始词频，请妥善保管。");
                set(h, APPLY, "导出本机数据");
                set(h, REVIEW, "预览范围");
                set(
                    h,
                    HINT,
                    "请先保存网页中的写作草稿。迁移文件含个人统计及词频，请妥善保管。",
                );
                if let Err(e) = self.export_preview() {
                    set(
                        h,
                        HINT,
                        &format!("暂时无法预览本机统计。{e}。其他功能仍可使用。"),
                    );
                }
            }
            IMPORT => {
                set(h,INFO,"选择从另一台设备导出的 .jilu 文件。先预览，再确认合并。\r\n重复记录会跳过，疑似重叠的清风和写作记录可以稍后处理。");
                set(h, REVIEW, "预览差异");
                set(h, APPLY, "确认合并");
                set(
                    h,
                    HINT,
                    "导入前会自动备份。合并期间会短暂退出主程序，完成后恢复。",
                );
            }
            LOG => {
                set(h,INFO,"选择一条迁移记录可以查看详情或撤销。撤销只影响该批次当前有效的贡献。\r\n本机后续采集、其他设备及已保存的便笺不受影响。");
                set(h, APPLY, "撤销所选批次");
                for entry in self.report.as_array().unwrap() {
                    let stamp = entry["at"].as_str().unwrap_or_default();
                    let who = names(&entry["info"]);
                    self.list(&format!(
                        "  {}    {}    {}    {}   {}   {}",
                        entry["id"],
                        date(stamp.get(..10).unwrap_or("")),
                        stamp.get(11..16).unwrap_or(""),
                        match entry["operation"].as_str() {
                            Some("legacy") => "历史迁移",
                            Some("resolve") => "处理冲突",
                            Some("export") => "导出",
                            Some("edit") => "本机修订",
                            _ => "导入",
                        },
                        who,
                        if entry["undone"].is_null() {
                            ""
                        } else {
                            "已撤销"
                        }
                    ));
                }
                if self.report.as_array().unwrap().is_empty() {
                    set(h, HINT, "还没有迁移记录。");
                } else {
                    self.select_first()?;
                }
            }
            ISSUES => {
                set(h,INFO,"按日期和统计类别选择待确认的记录。可先查看各来源的具体数据。\r\n合计前请确认两边独立采集，重复的历史只需选择一份。");
                set(h, APPLY, "保存处理结果");
                for row in self.report["conflicts"].as_array().unwrap() {
                    self.list(&format!(
                        "  {}    {}    {}",
                        date(row["day"].as_str().unwrap_or("")),
                        row["label"].as_str().unwrap_or(""),
                        row["reason"].as_str().unwrap_or("来源重叠")
                    ));
                }
                if self.report["conflicts"].as_array().unwrap().is_empty() {
                    set(h, HINT, "目前没有待确认的记录。");
                    self.show(INPUT, false);
                    self.show(ACTION, false);
                } else {
                    self.select_first()?;
                }
            }
            PREPARE => {
                set(h,INFO,"为另一台电脑准备同组资料。请选择本地空目录。\r\n资料含历史统计、应用名称和原始词频，不含便笺、剪藏和个人设置。");
                if w.host() {
                    set(h, APPLY, "生成新资料");
                    self.list("  1. 生成 Profile，将整个文件夹私下传到新电脑。");
                    self.list("  2. 将同版本程序更新包解压到新目录，与 Profile 并列。");
                    self.list("  3. 启动 SpaceTome 后，在“设备”里为新电脑命名。");
                    self.list("  4. 以后用“导出”和“导入”交换 .jilu 文件。");
                    set(
                        h,
                        HINT,
                        "请勿覆盖旧资料，或把使用过的 Profile 当成新电脑的初始资料。",
                    );
                } else {
                    for id in [LOCATION, BROWSE, APPLY] {
                        self.show(id, false);
                    }
                    set(h, HINT, "请在建立资料组的主机上准备新资料。");
                }
            }
            NAME => {
                set(h,INFO,&format!("{} {}    ·    迁移格式 {}    ·    统计库 v4\r\n选择设备后修改下方名称。已导入设备的别名只在这台电脑生效。",
                    space_core::EDITION, space_core::VERSION, FORMAT));
                set(h, APPLY, "保存名称");
                let mut owners: Vec<_> = w.devices.values().filter(|d| d.id != w.anchor).collect();
                owners.sort_by_key(|d| d.id != w.local);
                for d in &owners {
                    self.list(&format!(
                        "  {}    {}    {}    {}",
                        if d.id == w.local { "本机" } else { "来源" },
                        d.label,
                        d.edition,
                        &d.id[..8]
                    ));
                }
                self.report = json!(owners);
                self.select_first()?;
            }
            _ => {}
        }
        Ok(())
    }
    unsafe fn option(&mut self, label: &str, value: &str) {
        self.options.push(value.to_string());
        SendDlgItemMessageW(
            self.h,
            ACTION,
            CB_ADDSTRING,
            0,
            wide(label).as_ptr() as isize,
        );
    }
    unsafe fn on_select(&mut self) -> Result<()> {
        let Some(i) = self.selected_index() else {
            return Ok(());
        };
        match self.tab {
            NAME => {
                let d = &self.report[i];
                set(self.h, INPUT, d["label"].as_str().context("设备名称缺失")?);
                set(
                    self.h,
                    HINT,
                    &format!(
                        "设备编号 {}。修改名称不会改变编号或统计结果。",
                        d["id"].as_str().context("设备编号缺失")?
                    ),
                );
                self.selected = Some(d.clone());
            }
            LOG => {
                self.selected = Some(self.report[i].clone());
                set(self.h, HINT, &summary(&self.report[i]["info"]));
            }
            ISSUES => {
                let problem = self.report["conflicts"][i].clone();
                self.options.clear();
                SendDlgItemMessageW(self.h, ACTION, CB_RESETCONTENT, 0, 0);
                let k = problem["kind"].as_str().unwrap_or("");
                if problem["row"].is_number() {
                    self.option(
                        if problem["countsIncluded"] == true {
                            "确认峰值未知，保留已核实次数"
                        } else {
                            "忽略此条，保留当前数据"
                        },
                        "ignore",
                    );
                    if problem["reason"] != "旧版基准不明" && problem["countsIncluded"] != true
                    {
                        self.option("已核对，接受该修订", "accept");
                    }
                } else {
                    for item in problem["options"].as_array().unwrap() {
                        let id = item["owner"].as_str().unwrap();
                        self.option(&format!("使用 {} 的记录", label(&self.report, id)), id);
                    }
                    if matches!(k, WIND | WORDS) {
                        self.option("确认独立，直接合计", "sum");
                        if problem["options"].as_array().unwrap().len() >= 3 {
                            self.option("扣除可验证的共同基准", "net");
                        }
                    } else if k == HIST {
                        self.option("手动指定天数与小时", "custom");
                    } else if WRITING.contains(&k) {
                        self.option("手动指定字数与分钟", "custom");
                    }
                }
                self.selected = Some(problem.clone());
                self.show(INPUT, !problem["row"].is_number() && WRITING.contains(&k));
                set(self.h, INPUT, "");
                SendDlgItemMessageW(self.h, ACTION, CB_SETCURSEL, 0, 0);
                set(
                    self.h,
                    HINT,
                    if problem["countsIncluded"] == true {
                        "历史峰值无法按设备拆分。已计入可核实的按键次数，未知峰值不按零处理。"
                    } else if problem["row"].is_number() {
                        "此项尚未计入合计。请查看差异，确认来源后再处理。"
                    } else if k == HIST {
                        "可选择一方，或手动输入写作天数和总小时，如 120 250.5。其余指标沿用当前报告。"
                    } else if WRITING.contains(&k) {
                        "可选择一方，或手动输入字数和分钟，如 3200 90。其余指标沿用当前报告。"
                    } else {
                        "确认两边是独立统计后才能合计。拿不准时可以保留待确认。"
                    },
                );
            }
            _ => {}
        }
        Ok(())
    }

    unsafe fn dates(&self) -> Result<(String, String)> {
        let mut lo = get(self.h, FROM);
        let mut hi = get(self.h, TO);
        if lo.is_empty() {
            lo = START.into();
        }
        if hi.is_empty() {
            hi = END.into();
        }
        exchange::range(&lo, &hi)?;
        Ok((lo, hi))
    }
    unsafe fn export_preview(&self) -> Result<Value> {
        let (lo, hi) = self.dates()?;
        let data = self.data;
        let (summary, empty) = task::run(self.h, "正在预览导出范围…", |_| {
            let mut db = db::open(&operations::main_file(data)?, false, false)?;
            let c = db.transaction()?;
            let p = exchange::export(&c, data, &lo, &hi, false)?;
            Ok((exchange::describe(&p)?, p.streams.is_empty()))
        })?;
        self.clear();
        self.rows(&summary);
        if empty {
            self.list("  本机还没有新增记录，随包带入的主机历史不会重复导出。");
        }
        Ok(summary)
    }
    unsafe fn rows(&self, r: &Value) {
        if r["duplicate"] == true {
            self.list(if r["undone"] == true {
                "  此文件已撤销，重复导入不会再次生效。"
            } else {
                "  这些记录已处理，没有需要重复累计的统计。"
            });
            return;
        }
        let dates = r["days"].as_array().cloned().unwrap_or_default();
        if let (Some(a), Some(b)) = (dates.first(), dates.last()) {
            self.list(&format!(
                "  {}    {} 至 {}    {} 天",
                names(r),
                date(a.as_str().unwrap()),
                date(b.as_str().unwrap()),
                grouped(dates.len())
            ));
        }
        self.list(&format!("  {}", summary(r)));
        if let Some(n) = r["sharedReferences"].as_i64().filter(|&n| n > 0) {
            self.list(&format!(
                "  共同清风历史 {} 项    仅核对内容摘要，合计不重复增加。",
                grouped(n)
            ));
        }
        if let Some(counts) = r["counts"].as_object() {
            self.list(&format!(
                "  {}",
                counts
                    .iter()
                    .map(|(k, n)| format!("{k} {} 天", grouped(n)))
                    .collect::<Vec<_>>()
                    .join("    ")
            ));
        }
        if r["applied"].is_number() {
            let len = |k: &str| grouped(r[k].as_array().map_or(0, |a| a.len()));
            self.list(&format!(
                "  新增 {} 天    同日 {} 天    已处理 {} 天    修订 {} 天    待确认 {} 项",
                len("newDays"),
                len("overlap"),
                len("unchanged"),
                len("revised"),
                len("conflicts")
            ));
        }
        if !r["unchangedRows"].is_null() {
            self.list(&format!(
                "  已排除旧包基准 {} 项    无法核实 {} 项    峰值不明 {} 天",
                grouped(&r["unchangedRows"]),
                grouped(&r["unverified"]),
                grouped(r["unknownPeaks"].as_array().map_or(0, |v| v.len()))
            ));
        }
        if let Some(t) = r["timeZoneWarning"].as_str() {
            self.list(&format!("  来源时区 {t} 与本机不同，按原日期统计。"));
        }
        for note in r["warnings"].as_array().into_iter().flatten() {
            self.list(&format!("  {}", note.as_str().unwrap_or("")));
        }
        for line in r["details"].as_array().into_iter().flatten() {
            self.list(&format!(
                "  {}    {}    {}",
                date(line[0].as_str().unwrap_or("")),
                line[1].as_str().unwrap_or(""),
                line[2].as_str().unwrap_or("")
            ));
        }
    }
    unsafe fn location(&self) -> Result<PathBuf> {
        let file = get(self.h, LOCATION);
        let p = PathBuf::from(file.trim_matches('"'));
        ensure!(p.is_absolute(), "请浏览或填写本机完整路径");
        for dir in p.parent().context("请选择本机目录")?.ancestors() {
            space_storage::checked_dir(dir)?;
        }
        Ok(p)
    }
    unsafe fn browse(&mut self) -> Result<()> {
        self.preview = None;
        if self.tab == PREPARE {
            return browse_dir(self.h);
        }
        let initial = if self.tab == EXPORT {
            let r = self.export_preview()?;
            let days = r["days"].as_array().context("日期范围为空")?;
            let Some(first) = days.first() else {
                bail!("当前日期范围内没有本机记录")
            };
            format!(
                "迹录-{}-{}至{}.jilu",
                space_core::EDITION,
                first.as_str().unwrap().replace('-', ""),
                days.last().unwrap().as_str().unwrap().replace('-', "")
            )
        } else {
            String::new()
        };
        if let Some(s) = choose(self.h, self.tab == EXPORT, &initial) {
            set(self.h, LOCATION, &s);
            if self.tab == IMPORT {
                self.review()?;
            }
        }
        Ok(())
    }
    unsafe fn review(&mut self) -> Result<()> {
        match self.tab {
            EXPORT => {
                self.export_preview()?;
            }
            IMPORT => {
                self.preview = None;
                let path = self.location()?;
                let data = self.data;
                let value = task::run(self.h, "正在读取资料并预览差异…", |_| {
                    let c = db::open(&operations::main_file(data)?, true, false)?;
                    let pack = exchange::read(&path)?;
                    operations::preview(&c, data, &pack)
                })?;
                self.clear();
                self.rows(&value);
                self.preview = Some((path.to_string_lossy().to_string(), hash(value.to_string())));
                set(
                    self.h,
                    HINT,
                    if value["duplicate"] == true {
                        "已识别为旧记录，不会重复累计。"
                    } else {
                        "请核对日期和明细。确认后将自动备份，疑似重叠记录可在“待确认”中处理。"
                    },
                );
            }
            LOG => {
                let entry = self.selected.as_ref().context("请先选择记录")?;
                let info = &entry["info"];
                let mut text = format!("批次 {}\n{}\n", entry["id"], summary(info));
                if let Some(reason) = info["reason"].as_str() {
                    text.push_str(&format!("\n{reason}\n"));
                }
                for original in info["before"].as_array().into_iter().flatten() {
                    text.push_str(&format!(
                        "\n{}  ·  {}\n{}",
                        original["label"].as_str().unwrap_or("原值"),
                        original["hash"].as_str().unwrap_or(""),
                        display_metrics(&original["data"])
                    ));
                }
                if info["result"].is_object() {
                    text.push_str(&format!(
                        "\n\n最终采用\n{}",
                        display_metrics(&info["result"])
                    ));
                }
                for line in entry["info"]["details"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .take(12)
                {
                    text.push_str(&format!(
                        "\n{}   {}   {}",
                        date(line[0].as_str().unwrap_or("")),
                        line[1].as_str().unwrap_or(""),
                        line[2].as_str().unwrap_or("")
                    ));
                }
                message(self.h, &text);
            }
            ISSUES => {
                message(self.h, &self.issue_text()?);
            }
            _ => {}
        }
        Ok(())
    }
    fn issue_text(&self) -> Result<String> {
        let row = self.selected.as_ref().context("请先选择记录")?;
        let mut text = format!(
            "{}   {}\n",
            date(row["day"].as_str().unwrap_or("")),
            row["label"].as_str().unwrap_or("")
        );
        if let Some(reason) = row["reason"].as_str() {
            text.push_str(&format!(
                "{}\n{}，{}。\n{}",
                label(&self.report, row["owner"].as_str().unwrap_or("")),
                reason,
                if row["countsIncluded"] == true {
                    "已计入核实的次数，未用主机峰值补齐"
                } else {
                    "未计入合计"
                },
                display_metrics(&row["data"])
            ));
        }
        for opt in row["options"].as_array().into_iter().flatten() {
            let fields = display_metrics(&opt["data"]);
            let owner = opt["owner"].as_str().unwrap();
            text.push_str(&format!(
                "\n{}  ·  {}\n{}\n",
                label(&self.report, owner),
                opt["hash"].as_str().unwrap_or(""),
                fields
            ));
        }
        Ok(text)
    }
    unsafe fn resolve(&mut self) -> Result<()> {
        let mut req = self.selected.clone().context("请先选择待确认记录")?;
        let idx = SendDlgItemMessageW(self.h, ACTION, CB_GETCURSEL, 0, 0) as usize;
        let policy = self.options.get(idx).context("请选择处理方式")?;
        let mut choice = json!({"use":policy});
        if policy == "custom" {
            let raw = get(self.h, INPUT);
            let mut fields = raw.split_whitespace();
            let n = fields
                .next()
                .context("请输入数量")?
                .parse::<i64>()
                .context("请用整数填写数量")?;
            let minutes = fields
                .next()
                .context("请输入时长")?
                .parse::<f64>()
                .context("时长无效")?;
            ensure!(
                n >= 0 && minutes.is_finite() && minutes >= 0. && fields.next().is_none(),
                "用空格隔开数量和时长"
            );
            let mut entry = if req["kind"] == WEEK {
                let mut row = req["options"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|v| v["owner"] == req["current"][0])
                    .context("请核对原周报")?["report"]
                    .clone();
                row.as_object_mut().unwrap().remove("origin");
                row.as_object_mut().unwrap().remove("evidenceId");
                row
            } else {
                json!({})
            };
            let (count, duration) = match req["kind"].as_str() {
                Some(HIST) => ("writingDays", "totalHours"),
                Some(TOTAL) => ("totalWords", "totalMinutes"),
                _ => ("words", "durationMinutes"),
            };
            entry[count] = json!(n);
            entry[duration] = json!(minutes);
            choice["entry"] = entry;
        }
        let action = match policy.as_str() {
            "sum" => "两端独立，直接合计".into(),
            "net" => "扣除共同基准".into(),
            "custom" => get(self.h, INPUT),
            "accept" => "采用此项".into(),
            "ignore" => "忽略此项".into(),
            id => label(&self.report, id),
        };
        if !ask(
            self.h,
            &format!("{}\n确认采用「{}」？", self.issue_text()?, action),
        ) {
            return Ok(());
        }
        req["decision"] = choice;
        self.offline(
            "常驻服务已暂停，正在处理待确认记录…",
            |profile, data, _| {
                operations::with_write(profile, data, true, |c| view::resolve(c, data, &req))
            },
        )?;
        self.switch(ISSUES)
    }

    unsafe fn finish(&mut self) -> Result<()> {
        PostQuitMessage(0);
        Ok(())
    }
    unsafe fn apply(&mut self) -> Result<()> {
        match self.tab {
            EXPORT => {
                if get(self.h, LOCATION).is_empty() {
                    self.browse()?;
                    if get(self.h, LOCATION).is_empty() {
                        return Ok(());
                    }
                }
                let file = self.location()?;
                ensure!(!file.try_exists()?, "为保留原文件，请换一个导出文件名");
                let (lo, hi) = self.dates()?;
                let (value, warnings) = self.offline(
                    "常驻服务已暂停，正在刷新清风统计和词频…",
                    |profile, data, progress| {
                        let warnings = runtime::refresh(profile, data)?;
                        progress("常驻服务已暂停，正在导出并校验文件…");
                        let result = operations::with_write(profile, data, false, |c| {
                            let pack = exchange::export(c, data, &lo, &hi, true)?;
                            ensure!(!pack.streams.is_empty(), "没有需要导出的本机数据");
                            let report = exchange::describe(&pack)?;
                            exchange::write(&pack, &file)?;
                            begin_batch(c, &pack.token, "export", &report)?;
                            Ok(report)
                        })?;
                        Ok((result, warnings))
                    },
                )?;
                self.clear();
                self.rows(&value);
                set(
                    self.h,
                    HINT,
                    &format!("已导出并校验。{warnings} 请在另一台电脑用“导入文件”打开。"),
                );
            }
            PREPARE => {
                if get(self.h, LOCATION).is_empty() {
                    self.browse()?;
                    if get(self.h, LOCATION).is_empty() {
                        return Ok(());
                    }
                }
                let folder = self.location()?;
                if !ask(self.h, &format!("在 {} 中生成新电脑的 Profile？\n\n将暂时退出并恢复本机程序。资料包含本组统计和原始词频，屏蔽词库只影响显示。请勿公开此文件夹。", folder.display())) {
                    return Ok(());
                }
                self.offline("正在为新电脑准备资料…", |profile, data, _| {
                    operations::prepare_device(profile, data, &folder)
                })?;
                set(
                    self.h,
                    HINT,
                    "已生成 Profile。请与程序更新包放在新目录中，再启动 SpaceTome。",
                );
            }
            IMPORT => {
                let path = self.location()?;
                if self
                    .preview
                    .as_ref()
                    .is_none_or(|(p, _)| Path::new(p) != path)
                {
                    self.review()?;
                    return Ok(());
                }
                let (_, signature) = self.preview.take().unwrap();
                if !ask(
                    self.h,
                    "确认合并已预览的统计？将自动备份，暂时退出并恢复本机程序。",
                ) {
                    return Ok(());
                }
                let info = self.offline(
                    "常驻服务已暂停，正在备份、核对并合并资料…",
                    |profile, data, _| {
                        let p = exchange::read(&path)?;
                        operations::with_write(profile, data, true, |c| {
                            let v = exchange::apply(c, data, &p)?;
                            operations::verify_result(&v, &signature)?;
                            Ok(v)
                        })
                    },
                )?;
                self.clear();
                self.rows(&info);
                set(
                    self.h,
                    HINT,
                    "已核对并完成处理。请重新打开迹录，待定项目可在“待确认”中查看。",
                );
            }
            ISSUES => self.resolve()?,
            LOG => {
                let entry = self.selected.as_ref().context("请选择迁移记录")?;
                ensure!(
                    entry["undone"].is_null()
                        && matches!(
                            entry["operation"].as_str(),
                            Some("import" | "resolve" | "legacy")
                        ),
                    "仅支持撤销有效的导入和冲突处理记录"
                );
                let id = entry["id"].as_i64().context("无效批次")?;
                if ask(
                    self.h,
                    &format!("确认撤销第 {id} 批统计？本机后来的记录和本地文件会保留。"),
                ) {
                    self.offline(
                        "常驻服务已暂停，正在备份并撤销所选批次…",
                        |profile, data, _| {
                            operations::with_write(profile, data, true, |c| exchange::undo(c, id))
                        },
                    )?;
                    self.switch(LOG)?;
                    set(self.h, HINT, "撤销完成。重新打开迹录即可查看。");
                }
            }
            NAME => {
                let name = get(self.h, INPUT);
                let owner = self
                    .selected
                    .as_ref()
                    .and_then(|v| v["id"].as_str())
                    .context("请选择设备")?;
                self.offline(
                    "常驻服务已暂停，正在保存设备名称…",
                    |profile, data, _| {
                        operations::with_write(profile, data, true, |c| {
                            operations::rename(c, owner, &name)
                        })
                    },
                )?;
                self.switch(NAME)?;
                set(
                    self.h,
                    HINT,
                    &format!("已更新显示名称为「{name}」。请重新打开迹录查看。"),
                );
            }
            _ => {}
        }
        Ok(())
    }
    unsafe fn event(&mut self, id: i32, notification: u32) -> Result<()> {
        match id {
            EXPORT | IMPORT | LOG | ISSUES | PREPARE | NAME => self.switch(id)?,
            LIST if notification == LBN_SELCHANGE => self.on_select()?,
            LIST if notification == LBN_DBLCLK => self.review()?,
            BROWSE => self.browse()?,
            REVIEW => self.review()?,
            APPLY => self.apply()?,
            QUICK => runtime::show(space_protocol::window::HostCommand::Jilu)?,
            OPEN_NOTES => runtime::show(space_protocol::window::HostCommand::SpaceNotes)?,
            SETTINGS => runtime::settings(self.profile)?,
            CANCEL => self.finish()?,
            _ => {}
        }
        Ok(())
    }
}
fn display_metrics(data: &Value) -> String {
    data.as_object()
        .into_iter()
        .flatten()
        .map(|(k, v)| {
            format!(
                "{} {}",
                match k.as_str() {
                    "keys" => "键盘",
                    "clicks" => "点击",
                    "peak" => "峰值按键",
                    "actions" => "快捷键",
                    "spaces" => "空格",
                    "chars" => "字符",
                    "commits" => "上屏",
                    "activeMillis" => "活跃毫秒",
                    "terms" => "词条",
                    "hits" => "词次",
                    "words" => "字数",
                    "minutes" => "分钟",
                    "writingDays" => "写作天数",
                    "totalHours" => "小时",
                    _ => k,
                },
                if v.is_null() {
                    "未知".into()
                } else {
                    grouped(v)
                }
            )
        })
        .collect::<Vec<String>>()
        .join("    ")
}
fn label(report: &Value, id: &str) -> String {
    report["devices"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|d| d["id"] == id)
        .and_then(|d| d["label"].as_str())
        .unwrap_or("其他设备")
        .to_string()
}
fn names(v: &Value) -> String {
    v["owners"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>()
        .join("、")
}
fn summary(v: &Value) -> String {
    if v["keys"].is_null() {
        return format!(
            "{}    {}    {}",
            date(v["day"].as_str().unwrap_or("")),
            v["label"].as_str().unwrap_or("请先预览"),
            v["action"].as_str().unwrap_or("")
        );
    }
    format!(
        "键盘 {}　点击 {}　空格 {}　快捷键 {}",
        grouped(&v["keys"]),
        grouped(&v["clicks"]),
        grouped(&v["spaces"]),
        grouped(&v["actions"])
    )
}

use space_platform::folder;
unsafe fn browse_dir(h: HWND) -> Result<()> {
    folder::browse_dir(h, LOCATION, "选择保存新电脑资料的本地空目录");
    Ok(())
}

#[cfg(test)]
mod quantity_tests {
    use super::*;

    #[test]
    fn group_counts_only_in_display_strings() {
        let row = serde_json::json!({"keys":12345,"clicks":1111,"spaces":888,"actions":1010});
        assert_eq!(
            summary(&row),
            "键盘 12,345　点击 1,111　空格 888　快捷键 1,010"
        );
        assert_eq!(
            display_metrics(&serde_json::json!({"minutes": 12345.5})),
            "分钟 12,345.5"
        );
        assert_eq!(row["keys"], 12345);
    }
}
