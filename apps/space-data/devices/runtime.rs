//! Control only this installation's host. Never kill a writer. Close with
//! a timed stop request, verify the exit code and take the service lease.
use super::*;
use space_protocol::window::{HostCommand, CMD, DESKTOP_MARK, HOST, PAUSED_MARK};
use std::{
    os::windows::fs::OpenOptionsExt,
    process::Command,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    System::{Registry::*, SystemInformation::GetTickCount64},
    UI::WindowsAndMessaging::*,
};
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
fn host_exe() -> Result<PathBuf> {
    Ok(space_storage::install::Module::SpaceTome.companion(&std::env::current_exe()?))
}
use space_platform::process::Process;
/// Best effort after the cleanup releases the writer. No contents or paths
/// cross this message. Reuse the same installation check as host commands.
pub(crate) fn clipboard_cleaned() {
    if let Ok(Some((window, _process))) = find() {
        unsafe {
            PostMessageW(window, space_protocol::window::CLIP_CLEANED, 0, 0);
        }
    }
}
fn find() -> Result<Option<(HWND, Process)>> {
    let path = host_exe()?.to_string_lossy().to_lowercase();
    let mut h = 0;
    loop {
        h = unsafe { FindWindowExW(0, h, wide(HOST).as_ptr(), std::ptr::null()) };
        if h == 0 {
            return Ok(None);
        }
        unsafe {
            let mut pid = 0;
            GetWindowThreadProcessId(h, &mut pid);
            if let Some(p) = Process::running_at(pid, &path) {
                return Ok(Some((h, p)));
            }
        }
    }
}
#[derive(Default, Clone, Copy, PartialEq, Eq)]
struct Paused {
    control: bool,
    recording: bool,
}
impl Paused {
    fn read(h: isize) -> Self {
        unsafe {
            Self {
                control: GetPropW(h, wide(PAUSED_MARK).as_ptr()) != 0,
                recording: GetPropW(
                    h,
                    wide(space_protocol::window::RECORDER_PAUSED_MARK).as_ptr(),
                ) != 0,
            }
        }
    }
}
fn launch(paused: Paused) -> Result<()> {
    let exe = host_exe()?;
    space_storage::check_file(&exe)?;
    let mut cmd = Command::new(&exe);
    cmd.current_dir(exe.parent().unwrap()).arg("--daily");
    if paused.control {
        cmd.arg("--control-paused");
    }
    if paused.recording {
        cmd.arg("--recording-paused");
    }
    cmd.spawn()?;
    Ok(())
}
pub fn show(action: HostCommand) -> Result<()> {
    let origin = space_platform::activation::foreground();
    if find()?.is_none() {
        launch(Paused::default())?;
    }
    let start = Instant::now();
    loop {
        if let Some((h, process)) = find()? {
            if unsafe { GetPropW(h, wide(DESKTOP_MARK).as_ptr()) } != 0 {
                if space_platform::activation::foreground() != origin {
                    return Ok(());
                }
                let pid =
                    unsafe { windows_sys::Win32::System::Threading::GetProcessId(process.raw()) };
                space_platform::activation::post_reveal(h, pid, CMD, action as usize, 0)
                    .context("工具窗口无法接收命令")?;
                return Ok(());
            }
        }
        ensure!(
            start.elapsed() < Duration::from_secs(6),
            "未能启动主程序，请先打开「SpaceTome.exe」"
        );
        std::thread::sleep(Duration::from_millis(60));
    }
}
struct Restart(Option<Paused>);
impl Drop for Restart {
    fn drop(&mut self) {
        if let Some(paused) = self.0.take() {
            let _ = launch(paused);
        }
    }
}
fn restore(profile: &Path, paused: Paused) -> Result<()> {
    launch(paused)?;
    // Both the migration task and the windowless recovery child run outside
    // the service runtime. Drive this single restart probe on their thread.
    ensure!(
        tokio::runtime::Handle::try_current().is_err(),
        "请在迁移工作线程确认恢复状态"
    );
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(wait_for_restore(profile, paused))
}
async fn wait_for_restore(profile: &Path, paused: Paused) -> Result<()> {
    tokio::time::timeout(Duration::from_secs(7), async {
        loop {
            if let Some((h, process)) = find()? {
                let ready = || unsafe {
                    process.running()
                        && GetPropW(h, wide(DESKTOP_MARK).as_ptr()) != 0
                        && Paused::read(h) == paused
                };
                if ready() && crate::ipc::recording_ready(profile, None).await.is_ok() && ready() {
                    return Ok(());
                }
            }
            tokio::time::sleep(Duration::from_millis(70)).await;
        }
    })
    .await
    .context("尚未确认主程序和统计写入恢复运行")?
}

#[derive(Debug)]
pub struct CompletedBeforeRestoreFailure;
impl std::fmt::Display for CompletedBeforeRestoreFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(
            "资料操作已完成，常驻程序恢复未确认。请勿重复提交，请检查托盘或双击「SpaceTome.exe」。",
        )
    }
}

pub fn offline<T>(
    profile: &Path,
    progress: &dyn Fn(&'static str),
    task: impl FnOnce() -> Result<T>,
) -> Result<T> {
    offline_for(profile, None, progress, task, |_| {})
}

// The host bounds its own wait for SpaceData. Its successful exit need not
// coincide with the final WAL checkpoint and the service releasing its lock.
fn activity_lease(
    profile: &Path,
    timeout: Duration,
    progress: &dyn Fn(&'static str),
) -> Result<fs::File> {
    let deadline = Instant::now() + timeout;
    let mut notified = false;
    loop {
        let lock = paths::at(profile, &["Runtime", "activity.lock"])?;
        match fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .share_mode(0)
            .open(lock)
        {
            Ok(lease) => return Ok(lease),
            Err(e) if e.raw_os_error() == Some(ERROR_SHARING_VIOLATION as i32) => {
                let left = deadline.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    return Err(e).context("统计服务尚未退出，未修改资料");
                }
                if !notified {
                    progress("正在等待统计服务完成写入…");
                    notified = true;
                }
                std::thread::sleep(left.min(Duration::from_millis(80)));
            }
            Err(e) => return Err(e).context("无法取得统计服务锁，未修改资料"),
        }
    }
}

#[test]
fn service_lease_waits_only_for_sharing_conflicts_and_stays_exclusive() -> Result<()> {
    let profile = crate::test_output::root().join(random_id()?);
    let acquire = |wait| activity_lease(&profile, wait, &|_| panic!("unexpected retry"));
    let timeout = Duration::from_secs(1);
    // A missing runtime directory is not a draining service.
    assert!(acquire(timeout).is_err());
    fs::create_dir_all(profile.join("Runtime"))?;
    let writer = std::cell::Cell::new(Some(acquire(timeout)?));
    let busy = acquire(Duration::ZERO).unwrap_err();
    assert_eq!(
        busy.downcast_ref::<std::io::Error>()
            .unwrap()
            .raw_os_error(),
        Some(ERROR_SHARING_VIOLATION as i32)
    );
    let lease = activity_lease(&profile, timeout, &|_| {
        drop(writer.take().expect("only one progress notification"));
    })?;
    assert!(acquire(Duration::ZERO).is_err());
    drop(lease);
    acquire(Duration::ZERO)?;
    Ok(())
}

/// A recovery request may stop only the host which started it. Deliver its
/// receipt after releasing the database lease and before launching the host.
pub(super) fn offline_for<T>(
    profile: &Path,
    owner: Option<u32>,
    progress: &dyn Fn(&'static str),
    task: impl FnOnce() -> Result<T>,
    before_restart: impl FnOnce(&Result<T>),
) -> Result<T> {
    let mut restart = Restart(None);
    let result = (|| {
        if let Some((h, proc)) = find()? {
            if let Some(pid) = owner {
                ensure!(
                    unsafe { windows_sys::Win32::System::Threading::GetProcessId(proc.raw()) }
                        == pid,
                    "发起恢复的主程序已切换"
                );
            }
            progress("正在保存最后一批统计，等待常驻程序退出…");
            let paused = Paused::read(h);
            let deadline = (unsafe { GetTickCount64() } + 8000) as usize;
            let exited =
                unsafe { PostMessageW(h, space_protocol::window::STOP_FOR_TRANSFER, deadline, 0) }
                    != 0
                    && proc.wait(16000);
            let success = exited && proc.exit_code() == Some(0);
            ensure!(exited, "主程序未按时退出。未执行迁移，请检查常驻程序后重试");
            restart.0 = Some(paused);
            ensure!(
                success,
                "主程序退出异常，最后一批统计可能未保存。未执行迁移，请检查磁盘和目录权限"
            );
        } else {
            ensure!(owner.is_none(), "发起恢复的主程序已退出");
        }
        let _lease = activity_lease(profile, Duration::from_secs(12), progress)?;
        ensure!(
            !operations::pending(profile)?,
            "{}",
            operations::PENDING_INPUT
        );
        crate::monitor::ensure_settled(profile)?;
        task()
    })();
    // The exclusive lease and all task database handles have been released.
    if let Some(paused) = restart.0.take() {
        before_restart(&result);
        progress("正在恢复常驻程序与统计写入…");
        if let Err(e) = restore(profile, paused) {
            return match result {
                Ok(_) => Err(e.context(CompletedBeforeRestoreFailure)),
                Err(error) => Err(anyhow!(
                    "{error:#}。常驻程序恢复未确认，请检查托盘或双击「SpaceTome.exe」。{e:#}"
                )),
            };
        }
    }
    result
}
pub fn refresh(profile: &Path, data: &Path) -> Result<String> {
    if paths::Settings::new(profile)?
        .data
        .get("windInputDir")
        .is_none()
    {
        return Ok("清风未关联，沿用已保存记录。".into());
    }
    let c = db::open(&operations::main_file(data)?, true, false)?;
    let t = c.unchecked_transaction()?;
    let mut warnings = Vec::new();
    if wind::refresh_for_transfer(&t, profile).is_ok() {
        t.commit()?;
    } else {
        t.rollback()?;
        let date: String = c.query_row(
            "SELECT coalesce(max(day),'') FROM activity_days WHERE source='windinput'",
            [],
            |r| r.get(0),
        )?;
        warnings.push(format!("月报未更新，沿用现有记录 {}", window::date(&date)));
    }
    if let Err(error) = words::sync(profile) {
        let last = records::word_rows(data, START, END)
            .ok()
            .and_then(|v| v.0.into_keys().map(|(_, d)| d).max())
            .unwrap_or_default();
        let reason = if error.is::<words::SegmentationFailed>() {
            "清风「每日词云」分词失败"
        } else {
            "词频未更新"
        };
        warnings.push(format!("{reason}，沿用现有记录 {}", window::date(&last)));
    }
    Ok(warnings.join("。"))
}
pub fn root(profile: &Path) -> Result<&Path> {
    ensure!(
        profile.ends_with(space_storage::PROFILE_DIR),
        "当前路径并非日用资料目录"
    );
    profile.parent().context("无法定位工具根目录")
}
pub fn settings(profile: &Path) -> Result<()> {
    let path = root(profile)?.join("SpaceWindLink.exe");
    space_storage::check_file(&path)?;
    Command::new(&path)
        .current_dir(path.parent().unwrap())
        .spawn()?;
    Ok(())
}
// A local-only salted stamp detects a copied profile. The exchange identifier
// is random, never a hardware name or Windows account.
fn installation_tag(family: &str) -> String {
    let mut bytes = [0u8; 256];
    let mut len = bytes.len() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            wide("SOFTWARE\\Microsoft\\Cryptography").as_ptr(),
            wide("MachineGuid").as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            bytes.as_mut_ptr().cast(),
            &mut len,
        )
    };
    if status != 0 || len == 0 || len as usize > bytes.len() {
        return String::new();
    }
    let mut sha = Sha256::new();
    sha.update(family);
    sha.update(&bytes[..len as usize]);
    format!("{:x}", sha.finalize())
}
pub fn first_state(c: &Connection) -> Result<(bool, bool)> {
    let w = Workspace::require(c)?;
    let first: bool = c
        .prepare("SELECT 1 FROM app_state WHERE key='device_first_use'")?
        .exists([])?;
    let tag: String = c
        .query_row(
            "SELECT value FROM app_state WHERE key='device_installation'",
            [],
            |r| r.get(0),
        )
        .optional()?
        .unwrap_or_default();
    let next = installation_tag(&w.family);
    Ok((first, !tag.is_empty() && !next.is_empty() && tag != next))
}

pub fn activate(c: &Connection, new_id: bool) -> Result<()> {
    let w = Workspace::require(c)?;
    let (first, _) = first_state(c)?;
    if new_id || first {
        let previous = &w.devices[&w.local];
        let label = if first {
            previous.label.clone()
        } else {
            format!(
                "{}（新设备）",
                previous.label.chars().take(30).collect::<String>()
            )
        };
        let d = new_device(
            &label,
            &previous.edition,
            if first { "local" } else { "branch" },
        )?;
        save_device(&d, c)?;
        c.execute("UPDATE device_workspace SET local=?", [&d.id])?;
        if first {
            c.execute("DELETE FROM device_info WHERE id=?", [&w.local])?;
        }
    }
    c.execute(
        "INSERT OR REPLACE INTO app_state VALUES('device_installation',?)",
        [installation_tag(&w.family)],
    )?;
    c.execute("DELETE FROM app_state WHERE key='device_first_use'", [])?;
    Ok(())
}
