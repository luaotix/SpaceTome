//! Modal calls borrow only owned snapshots. The native window remains available
//! for painting, DPI changes and IPC while the OS runs a nested message loop.
use super::*;
use crate::native::wide;
use windows_sys::Win32::UI::Controls::Dialogs::*;

pub(super) enum Prompt {
    Context(Row, Vec<(u32, &'static str)>),
    Slot(Slots, usize, Vec<(String, String)>),
    Sites(sites::Menu, Vec<String>),
    Browse(bool),
    Keyboard,
    Warning(&'static str),
    #[cfg(test)]
    Reenter,
}
impl Prompt {
    pub(super) fn run(self, h: HWND) -> Box<dyn FnOnce(&mut State)> {
        match self {
            Self::Context(row, items) => {
                let choice = actions::menu(h, &items);
                Box::new(move |s| s.context_choice(row, choice))
            }
            Self::Slot(group, index, items) => {
                let labels: Vec<_> = items
                    .iter()
                    .enumerate()
                    .map(|(i, (name, _))| ((i + 1) as u32, name.as_str()))
                    .collect();
                let choice = actions::menu(h, &labels);
                Box::new(move |s| s.slot_choice(group, index, choice, items))
            }
            Self::Sites(mode, labels) => {
                let items: Vec<_> = labels
                    .iter()
                    .enumerate()
                    .map(|(i, s)| ((i + 1) as u32, s.as_str()))
                    .collect();
                let choice = actions::menu(h, &items);
                Box::new(move |s| {
                    if choice > 0 {
                        s.site_choice(mode, choice as usize - 1);
                    }
                })
            }
            Self::Keyboard => {
                let choice = actions::menu(h, &[(1, "导入双空格配列…"), (2, "恢复标准 108 键")]);
                let source = match choice {
                    1 => {
                        let Some(file) =
                            (unsafe { choose_file(h, "双空格键盘配列\0*.json\0") })
                        else {
                            return Box::new(|_| {});
                        };
                        Some(PathBuf::from(file))
                    }
                    2 => None,
                    _ => return Box::new(|_| {}),
                };
                Box::new(move |s| {
                    let Some(dir) = s.path.parent() else {
                        return s.error("未找到键控设置目录");
                    };
                    match space_storage::keyboard::select(dir, source.as_deref()) {
                        Ok(()) => {
                            unsafe {
                                frame::queue(crate::view::RELOAD);
                            }
                            s.notice.clear();
                        }
                        Err(_) => s.error("配列未保存，请检查文件格式与设置目录"),
                    }
                    s.invalidate();
                })
            }
            Self::Browse(folder) => {
                let path = unsafe { browse(h, folder) };
                Box::new(move |s| s.selected_path(path))
            }
            Self::Warning(message) => {
                crate::native::notify(h, message);
                Box::new(|_| {})
            }
            #[cfg(test)]
            Self::Reenter => {
                assert_eq!(window::use_state(|s| s.modal), Some(true));
                Box::new(|s| s.notice = "OK".into())
            }
        }
    }
}
unsafe fn browse(h: HWND, folder: bool) -> Option<String> {
    if folder {
        return space_platform::folder::choose_dir(h, "选择文件夹");
    }
    choose_file(h, "应用与快捷方式\0*.exe;*.lnk\0")
}

unsafe fn choose_file(h: HWND, pattern: &str) -> Option<String> {
    let mut buffer = vec![0u16; 32768];
    let filter = wide(pattern);
    let mut ofn: OPENFILENAMEW = zeroed();
    ofn.lStructSize = size_of::<OPENFILENAMEW>() as _;
    ofn.hwndOwner = h;
    ofn.lpstrFile = buffer.as_mut_ptr();
    ofn.nMaxFile = buffer.len() as _;
    ofn.lpstrFilter = filter.as_ptr();
    ofn.Flags = OFN_FILEMUSTEXIST | OFN_NODEREFERENCELINKS | OFN_NOCHANGEDIR | OFN_DONTADDTORECENT;
    if GetOpenFileNameW(&mut ofn) == 0 {
        return None;
    }
    String::from_utf16(&buffer[..buffer.iter().position(|&c| c == 0)?]).ok()
}

fn working_dir(path: &str) -> Option<Vec<u16>> {
    let p = Path::new(path);
    if p.is_absolute() && p.extension()?.eq_ignore_ascii_case("exe") {
        Some(wide(p.parent()?.to_str()?))
    } else {
        None
    }
}
fn shell(path: &str, locate: bool) -> bool {
    if path.is_empty() || path.contains('\0') {
        return false;
    }
    let Ok(sta) = space_platform::com::Apartment::new() else {
        return false;
    };
    if locate {
        return Path::new(path).is_absolute()
            && !path.contains('"')
            && space_platform::com::shell::locate(&sta, path);
    }
    let dir = working_dir(path);
    unsafe {
        ShellExecuteW(
            0,
            null(),
            wide(path).as_ptr(),
            null(),
            dir.as_ref().map_or(null(), |v| v.as_ptr()),
            SW_SHOWNORMAL,
        ) > 32
    }
}
pub(super) struct Launch {
    reply: Receiver<bool>,
    row: Option<Row>,
    generation: usize,
    query: String,
    error: &'static str,
}
impl State {
    pub(super) fn ask(&mut self, prompt: Prompt) {
        if self.modal {
            return;
        }
        self.modal = true;
        self.change_generation();
        self.prompt = Some(prompt);
    }
    pub(super) fn dispatch(
        &mut self,
        path: String,
        locate: bool,
        row: Option<Row>,
        error: &'static str,
    ) {
        if self.preview.is_some() {
            let name = row.as_ref().map_or("外部链接", |item| item.name.as_str());
            return self.preview_target(name);
        }
        if self.launches.len() >= 4 {
            return self.error("还有其他项目正在打开，请稍后再试");
        }
        let h = self.h;
        let (tx, reply) = std::sync::mpsc::channel();
        // The private test station never opens an application or browser.
        if space_storage::isolated_station() || cfg!(test) {
            let _ = tx.send(true);
        } else if std::thread::Builder::new()
            .name("SpaceTome-open".into())
            .spawn(move || {
                let ok = shell(&path, locate);
                if tx.send(ok).is_ok() {
                    unsafe {
                        PostMessageW(h, window::READY, 0, 0);
                    }
                }
            })
            .is_err()
        {
            return self.error(error);
        }
        self.results.dispatched = !self.pinned;
        self.launches.push(Launch {
            reply,
            row,
            generation: self.generation,
            query: self.query.clone(),
            error,
        });
        self.poll_launches();
    }
    pub(super) fn poll_launches(&mut self) {
        if self.launches.is_empty() {
            return;
        }
        for job in std::mem::take(&mut self.launches) {
            let ok = match job.reply.try_recv() {
                Ok(ok) => ok,
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    self.launches.push(job);
                    continue;
                }
                Err(_) => false,
            };
            let current =
                self.generation == job.generation && self.query == job.query && !self.modal;
            if ok {
                if let Some(row) = job.row {
                    if !matches!(row.source, Source::Disk(_))
                        && (!matches!(row.source, Source::Web { .. })
                            || self.index.lookup.contains_key(&row.id))
                    {
                        self.cfg.opened(&row.id, &job.query, &row.tokens);
                        self.persist();
                    }
                }
                if current {
                    self.auto_hide(false);
                }
            } else if current && self.visible {
                self.results.dispatched = false;
                self.error(job.error);
            } else if !self.modal {
                self.ask(Prompt::Warning(job.error));
            }
        }
    }
}

#[test]
fn only_executables_get_a_working_directory() {
    assert_eq!(
        working_dir(r"C:\portable\Tool.EXE"),
        Some(wide(r"C:\portable"))
    );
    assert_eq!(working_dir(r"C:\links\Tool.lnk"), None);
    assert_eq!(working_dir("https://example.org/tool.exe"), None);
}
