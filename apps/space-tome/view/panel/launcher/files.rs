//! Everything 1.4 QUERY2W. The payload contains 32-bit words even on x64.
//! IPC and client startup never wait on the host window or the input thread.
use super::{
    catalog::{self, Item, Row},
    prefs::{Filters, Rule},
};
use crate::native::wide;
use std::{
    path::Path,
    process::Command,
    ptr::null,
    sync::{
        atomic::{
            AtomicU32,
            Ordering::{Acquire, Release},
        },
        mpsc, Arc,
    },
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::HWND, Storage::FileSystem::GetLogicalDrives, System::DataExchange::COPYDATASTRUCT,
    UI::WindowsAndMessaging::*,
};

const QUERY: u32 = 18;
const PATH: u32 = 4;
const MAX_BYTES: usize = 1_100_000;
type Reply = Result<(usize, Vec<Row>), &'static str>;
pub(super) fn locations(filters: &Filters) -> Vec<Rule> {
    let mut items = vec![Rule::new("全部磁盘", "")];
    items.extend(filters.folders.iter().cloned());
    let mask = unsafe { GetLogicalDrives() };
    for i in 0..26 {
        if mask & (1 << i) != 0 {
            let letter = (b'A' + i) as char;
            items.push(Rule::new(&format!("{letter} 盘"), &format!(r"{letter}:\")));
        }
    }
    items
}
pub(super) fn kinds(filters: &Filters) -> Vec<Rule> {
    let mut items = vec![Rule::new("全部", ""), Rule::new("文件夹", "folder:")];
    items.extend(filters.types.iter().cloned());
    items.push(Rule::new("仅文件", "file:"));
    items
}
pub(super) fn term(raw: &str, location: &Rule, kind: &Rule) -> String {
    let mut parts = vec![];
    if !location.value.is_empty() {
        parts.push(format!(
            "path:\"{}\\\"",
            location.value.trim_end_matches('\\')
        ));
    }
    if !kind.value.is_empty() {
        parts.push(if matches!(kind.value.as_str(), "folder:" | "file:") {
            kind.value.clone()
        } else {
            format!("file: ext:{}", kind.value)
        });
    }
    if parts.is_empty() {
        return raw.into();
    }
    if !raw.trim().is_empty() {
        parts.push(format!("<{raw}>"));
    }
    parts.join(" ")
}
fn parse(bytes: &[u8], offset: usize, limit: usize) -> Option<(usize, Vec<Row>)> {
    let at = |n: usize| {
        bytes
            .get(n..n + 4)
            .and_then(|b| b.try_into().ok())
            .map(u32::from_le_bytes)
            .map(|v| v as usize)
    };
    let (total, count, start) = (at(0)?, at(4)?, at(8)?);
    if !(1..=10).contains(&limit)
        || total > i32::MAX as usize
        || count > limit
        || (count > 0 && (start != offset || start + count > total))
        || at(12)? != PATH as usize
        || bytes.len() < 20 + 8 * count
    {
        return None;
    }
    let mut rows = Vec::with_capacity(count);
    for i in 0..count {
        let pos = at(24 + 8 * i)?;
        if pos < 20 + count * 8 {
            return None;
        }
        let len = at(pos)?;
        if !(1..=32768).contains(&len) {
            return None;
        }
        let end = pos + 4 + 2 * len;
        if bytes.get(end..end + 2)? != [0, 0] {
            return None;
        }
        let w: Vec<u16> = bytes
            .get(pos + 4..end)?
            .chunks_exact(2)
            .map(|b| u16::from_le_bytes([b[0], b[1]]))
            .collect();
        let mut path = String::from_utf16(&w).ok()?;
        if path.len() == 2 && path.ends_with(':') {
            path.push('\\');
        }
        if path.contains(['\0', '"']) || !Path::new(&path).is_absolute() {
            return None;
        }
        rows.push(Item::disk(&path, at(20 + i * 8)? & 3 != 0));
    }
    Some((total, rows))
}

struct Query {
    cookie: u32,
    offset: usize,
    limit: usize,
    term: String,
    match_path: bool,
    send_at: Instant,
}
struct Pending {
    cookie: u32,
    offset: usize,
    limit: usize,
    started: Instant,
}
pub(super) struct Client {
    requests: mpsc::Sender<Query>,
    failures: mpsc::Receiver<(u32, &'static str)>,
    latest: Arc<AtomicU32>,
    pid: Arc<AtomicU32>,
    pending: Option<Pending>,
}
impl Drop for Client {
    fn drop(&mut self) {
        self.cancel();
    }
}
impl Client {
    pub fn start(receiver: HWND) -> Self {
        let (requests, rx) = mpsc::channel::<Query>();
        let (errors, failures) = mpsc::channel();
        let seed = space_platform::random_id()
            .ok()
            .and_then(|s| u32::from_str_radix(s.get(..7)?, 16).ok())
            .unwrap_or(0x20000);
        let latest = Arc::new(AtomicU32::new(seed + 0x10000));
        let pid = Arc::new(AtomicU32::new(0));
        let (current, owner) = (latest.clone(), pid.clone());
        let _ = thread::Builder::new()
            .name("launcher-everything".into())
            .spawn(move || {
                let private = space_storage::isolated_station();
                let mut last_start = None;
                while let Ok(job) = rx.recv() {
                    let live = || current.load(Acquire) == job.cookie;
                    if !live() {
                        continue;
                    }
                    if let Some(remaining) = job.send_at.checked_duration_since(Instant::now()) {
                        thread::sleep(remaining)
                    }
                    if !live() {
                        continue;
                    }
                    if let Err(e) = send(receiver, &job, &owner, private, &mut last_start, live) {
                        if live() && errors.send((job.cookie, e)).is_ok() {
                            unsafe {
                                PostMessageW(receiver, super::window::READY, 0, 0);
                            }
                        }
                    }
                }
            });
        Self {
            requests,
            failures,
            latest,
            pid,
            pending: None,
        }
    }
    pub fn cancel(&mut self) {
        self.latest.fetch_add(1, Release);
        self.pending = None;
    }
    pub fn query(
        &mut self,
        term: String,
        offset: usize,
        limit: usize,
        match_path: bool,
        debounce: bool,
    ) -> bool {
        self.cancel();
        if term.trim().is_empty()
            || term.contains('\0')
            || !(1..=10).contains(&limit)
            || offset > i32::MAX as usize
        {
            return false;
        }
        let cookie = self.latest.load(Acquire);
        let started = Instant::now();
        self.pid.store(0, Release);
        if self
            .requests
            .send(Query {
                cookie,
                term,
                offset,
                limit,
                match_path,
                send_at: started + Duration::from_millis(if debounce { 130 } else { 0 }),
            })
            .is_err()
        {
            return false;
        }
        self.pending = Some(Pending {
            cookie,
            offset,
            limit,
            started,
        });
        true
    }
    pub fn deadline(&self) -> Option<Duration> {
        Some(Duration::from_secs(16).saturating_sub(self.pending.as_ref()?.started.elapsed()))
    }
    pub fn poll(&mut self) -> Option<&'static str> {
        while let Ok((cookie, message)) = self.failures.try_recv() {
            if self
                .pending
                .as_ref()
                .is_some_and(|job| job.cookie == cookie)
            {
                self.cancel();
                return Some(message);
            }
        }
        if self
            .pending
            .as_ref()
            .is_some_and(|p| p.started.elapsed() > Duration::from_secs(16))
        {
            self.cancel();
            return Some("Everything 响应超时，点击重试");
        }
        None
    }
    /// WM_COPYDATA owns the buffer only until our window procedure returns.
    pub unsafe fn receive(&mut self, sender: HWND, data: isize) -> Option<Reply> {
        let job = self.pending.as_ref()?;
        let msg = (data as *const COPYDATASTRUCT).as_ref()?;
        if msg.dwData != job.cookie as usize
            || msg.lpData.is_null()
            || !(20..=MAX_BYTES).contains(&(msg.cbData as usize))
        {
            return None;
        }
        let expected = self.pid.load(Acquire);
        if expected == 0 {
            return None;
        }
        let mut source = 0;
        if sender == 0 || GetWindowThreadProcessId(sender, &mut source) == 0 || source != expected {
            return None;
        }
        let result = parse(
            std::slice::from_raw_parts(msg.lpData.cast::<u8>(), msg.cbData as usize),
            job.offset,
            job.limit,
        );
        self.cancel();
        Some(result.ok_or("Everything 返回的结果无效，点击重试"))
    }
}

fn send(
    receiver: HWND,
    q: &Query,
    owner: &AtomicU32,
    private: bool,
    last: &mut Option<Instant>,
    live: impl Fn() -> bool,
) -> Result<(), &'static str> {
    let cls = wide(if private {
        "EVERYTHING_TASKBAR_NOTIFICATION_(SpaceTomePanelFixture)"
    } else {
        "EVERYTHING_TASKBAR_NOTIFICATION"
    });
    let find = || unsafe { FindWindowW(cls.as_ptr(), null()) };
    if !private && find() == 0 && last.is_none_or(|t| t.elapsed() > Duration::from_secs(12)) {
        let exe = catalog::everything().ok_or("未找到 Everything，请启动客户端后重试")?;
        if !live() {
            return Ok(());
        }
        *last = Some(Instant::now());
        Command::new(&exe)
            .arg("-startup")
            .current_dir(Path::new(&exe).parent().unwrap_or(Path::new(".")))
            .spawn()
            .map_err(|_| "无法启动 Everything，点击重试")?;
    }
    let until = Instant::now() + Duration::from_secs(9);
    let target = loop {
        if !live() {
            return Ok(());
        }
        let h = find();
        let mut ready = 0;
        if h != 0
            && unsafe { SendMessageTimeoutW(h, WM_USER, 401, 0, SMTO_ABORTIFHUNG, 300, &mut ready) }
                != 0
            && ready != 0
        {
            break h;
        }
        if Instant::now() > until {
            return Err("Everything 尚未就绪，点击重试");
        }
        thread::sleep(Duration::from_millis(80));
    };
    if !live() {
        return Ok(());
    }
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(target, &mut pid);
    }
    if pid == 0 {
        return Err("Everything 已退出，点击重试");
    }
    owner.store(pid, Release);
    let mut payload: Vec<u8> = [
        receiver as u32,
        q.cookie,
        if q.match_path { 4 } else { 0 },
        q.offset as u32,
        q.limit as u32,
        PATH,
        1,
    ]
    .into_iter()
    .flat_map(u32::to_le_bytes)
    .collect();
    payload.extend(wide(&q.term).into_iter().flat_map(u16::to_le_bytes));
    let data = COPYDATASTRUCT {
        dwData: QUERY as usize,
        cbData: payload.len() as u32,
        lpData: payload.as_mut_ptr().cast(),
    };
    let mut ok = 0;
    if unsafe {
        SendMessageTimeoutW(
            target,
            WM_COPYDATA,
            receiver as usize,
            (&data as *const COPYDATASTRUCT) as isize,
            SMTO_ABORTIFHUNG,
            1400,
            &mut ok,
        )
    } == 0
        || ok == 0
    {
        return Err("Everything 未接受查询，请检查客户端权限后重试");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn filters_group_raw_expression_and_preserve_spaces() {
        let loc = Rule::new("样例", r"C:\Sample Files\");
        let typ = Rule::new("PDF", "pdf;epub");
        assert_eq!(
            term("文档|手册", &loc, &typ),
            r#"path:"C:\Sample Files\" file: ext:pdf;epub <文档|手册>"#
        );
        assert_eq!(
            term("", &Rule::new("E", r"E:\"), &Rule::new("目录", "folder:")),
            r#"path:"E:\" folder:"#
        );
    }
    #[test]
    fn unauthenticated_replies_do_not_consume_pending_queries() {
        let mut client = Client::start(0);
        client.pid.store(std::process::id(), Release);
        client.pending = Some(Pending {
            cookie: 12345,
            offset: 0,
            limit: 10,
            started: Instant::now(),
        });
        let mut payload = [0u32; 5];
        let message = COPYDATASTRUCT {
            dwData: 12345,
            cbData: 20,
            lpData: payload.as_mut_ptr().cast(),
        };
        for sender in [0, -1] {
            assert!(unsafe { client.receive(sender, &message as *const _ as isize) }.is_none());
            assert!(client.pending.is_some());
        }
    }
    #[test]
    fn rejects_truncated_and_unrelated_replies() {
        let name = wide(r"E:\demo.txt");
        let mut bytes: Vec<u8> = [1_u32, 1, 0, PATH, 1, 0, 28, name.len() as u32 - 1]
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect();
        bytes.extend(name.into_iter().flat_map(u16::to_le_bytes));
        assert_eq!(parse(&bytes, 0, 10).unwrap().1[0].name, "demo.txt");
        for i in 0..bytes.len() {
            assert!(parse(&bytes[..i], 0, 10).is_none())
        }
        assert!(parse(&bytes, 1, 10).is_none());
        bytes[24..28].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(parse(&bytes, 0, 10).is_none());
    }
}
