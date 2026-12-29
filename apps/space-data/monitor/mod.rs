//! SpaceData owns storage. SpaceMonitor owns the interactive desktop and samplers.
mod activity;
mod application;
pub use application::report as apps;
mod report;
mod storage;
#[cfg(test)]
#[path = "tests.rs"]
mod storage_tests;
use crate::{db, paths};
pub(crate) use report::input;
pub use report::{comparison, snapshot};
use std::{
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};
pub(crate) use storage::start_empty;
pub use storage::{ensure_schema, import, revision, verify};
mod vault;
use space_monitor_core::book;
use space_monitor_core::config::Settings;
use space_platform::{interactive, process::Wake};

#[derive(Default)]
struct Flags {
    activity: std::sync::Mutex<([bool; 3], book::Activity)>,
    wake: std::sync::OnceLock<(String, Wake)>,
    cancel_retry: tokio::sync::Notify,
    stop: AtomicBool,
    sampling: AtomicBool,
    failed: AtomicBool,
    saving_failed: AtomicBool,
    // Keep paths and arbitrary OS messages out of the HTTP response.
    fault: std::sync::Mutex<Option<&'static str>>,
    settings_ready: AtomicBool,
    apps: std::sync::Mutex<space_monitor_core::apps::Status>,
    pid: std::sync::atomic::AtomicU32,
}
impl Flags {
    fn notify_child(&self) {
        if let Some((_, wake)) = self.wake.get() {
            wake.signal();
        }
    }
    fn request_stop(&self) {
        self.stop.store(true, Ordering::Release);
        self.cancel_retry.notify_one();
        self.notify_child();
    }
    fn publish(&self, reading: &book::Activity) {
        let mut cache = self.activity.lock().unwrap();
        if cache.1 != *reading {
            cache.1 = reading.clone();
            drop(cache);
            self.notify_child();
        }
    }
}
#[derive(Default, Clone)]
pub struct Control(Arc<Flags>);

#[test]
fn changed_values_and_stop_wake_the_child_even_before_it_waits() {
    let flags = Flags::default();
    let (key, parent) = Wake::shared().unwrap();
    let peer = Wake::open(&key).unwrap();
    assert!(flags.wake.set((key, parent)).is_ok());
    let value = book::Activity {
        keys: Some(17),
        ..Default::default()
    };
    flags.publish(&value);
    assert!(peer.wait(0).unwrap());
    assert_eq!(flags.activity.lock().unwrap().1.keys, Some(17));
    flags.publish(&value);
    assert!(!peer.wait(0).unwrap());
    flags.request_stop();
    assert!(peer.wait(0).unwrap());
    assert!(flags.stop.load(Ordering::Acquire));
}
impl Control {
    pub fn status(&self) -> serde_json::Value {
        serde_json::json!({
            "pid":self.0.pid.load(Ordering::Acquire),"running":self.0.sampling.load(Ordering::Acquire),
            "settings":self.0.settings_ready.load(Ordering::Acquire),
            "reason":*self.0.fault.lock().unwrap(),
            "apps":*self.0.apps.lock().unwrap(),
            "failed":self.0.failed.load(Ordering::Acquire),
            "writeError":self.0.saving_failed.load(Ordering::Acquire)
        })
    }
}
#[derive(Default)]
pub struct Service {
    pub control: Control,
    task: Option<tokio::task::JoinHandle<()>>,
}
impl Service {
    pub async fn stop(mut self) {
        self.control.0.request_stop();
        if let Some(mut t) = self.task.take() {
            if tokio::time::timeout(std::time::Duration::from_secs(6), &mut t)
                .await
                .is_err()
            {
                t.abort();
                let _ = t.await;
            }
        }
    }
}
impl Drop for Service {
    fn drop(&mut self) {
        self.control.0.request_stop();
    }
}

pub fn ensure_settled(profile: &Path) -> anyhow::Result<()> {
    let file = paths::at(profile, &["Runtime", "SpaceMonitor.pending"])?;
    anyhow::ensure!(
        !file.try_exists()?,
        "机况还有待确认记录。请打开「SpaceTome.exe」，等待机况恢复写入后再试。请勿删除待提交文件。"
    );
    Ok(())
}

async fn supervise(
    store: &db::Store,
    profile: &Path,
    state: &Flags,
    stage: &mut &'static str,
) -> anyhow::Result<()> {
    use anyhow::{ensure, Context};
    use space_storage::install::Module;
    use std::process::Stdio;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let file = paths::at(profile, &["Runtime", "SpaceMonitor.pending"])?;
    *stage = "机况待提交记录重放失败";
    vault::replay(store, &file).await?;
    *stage = "机况安装路径或程序校验失败";
    let me = std::env::current_exe()?;
    let root = space_storage::install::root_for(&me).context("机况安装路径无效")?;
    let exe = Module::SpaceMonitor.checked(root)?;
    *stage = "机况进程启动失败";
    let mut command = tokio::process::Command::new(&exe);
    if let Some((key, _)) = state.wake.get() {
        command.env(book::WAKE_ENV, key);
    } else {
        command.env_remove(book::WAKE_ENV);
    }
    let mut child = command
        .current_dir(exe.parent().unwrap())
        .arg("--daily")
        .arg(std::process::id().to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;
    *stage = "机况进程通信中断";
    let mut input = child.stdout.take().unwrap();
    let mut output = child.stdin.take().unwrap();
    state.pid.store(child.id().unwrap(), Ordering::Release);
    let mut started = false;
    let mut receiver = vault::Receiver::new()?;
    loop {
        let len =
            match tokio::time::timeout(std::time::Duration::from_secs(12), input.read_u32_le())
                .await?
            {
                Ok(len) => len,
                Err(_) => break,
            };
        ensure!(len <= 8 * 1024 * 1024, "机况请求过大");
        let mut buffer = vec![0; len as usize];
        input.read_exact(&mut buffer).await?;
        let msg = serde_json::from_slice::<book::Request>(&buffer)?;
        let response = match msg {
            book::Request::Start if !started => {
                started = true;
                serde_json::to_vec(&store.read(vault::seed).await?)?
            }
            book::Request::Heartbeat {
                activity,
                sampling,
                settings_ready,
                failed,
                apps,
            } if started => {
                *state.apps.lock().unwrap() = apps;
                state
                    .settings_ready
                    .store(settings_ready, Ordering::Release);
                state.sampling.store(sampling, Ordering::Release);
                state.saving_failed.store(failed, Ordering::Release);
                *state.fault.lock().unwrap() = None;
                state.failed.store(false, Ordering::Release);
                let mut cache = state.activity.lock().unwrap();
                if cache.0 != activity {
                    cache.0 = activity;
                    store.readout.notify_one();
                }
                serde_json::to_vec(&(state.stop.load(Ordering::Acquire), &cache.1))?
            }
            book::Request::Save(op) if started => {
                let sequence = op.sequence();
                let committed = receiver.save(store, &file, op).await.is_ok();
                serde_json::to_vec(&book::SaveAck {
                    sequence,
                    committed,
                })?
            }
            _ => anyhow::bail!("机况通信顺序异常"),
        };
        output.write_u32_le(response.len() as u32).await?;
        output.write_all(&response).await?;
    }
    *stage = "机况进程异常退出";
    ensure!(child.wait().await?.success(), "机况异常退出");
    Ok(())
}

pub async fn start(
    store: &db::Store,
    profile: &Path,
    supervised: bool,
    wind: crate::jobs::Job,
) -> Service {
    let mut service = Service::default();
    if !supervised
        || !space_storage::daily_mode()
        || !(interactive()
            || (space_storage::isolated_station()
                && std::env::var("SPACE_TEST_MONITOR").as_deref() == Ok("synthetic")))
        || !matches!(store.read(|c|storage::get(c,"enabled")).await,Ok(Some(s)) if s=="1")
    {
        return service;
    }
    if let Ok(pair) = Wake::shared() {
        let _ = service.control.0.wake.set(pair);
    }
    let control = service.control.clone();
    let (store, profile) = (store.clone(), profile.to_owned());
    service.task = Some(tokio::spawn(async move {
        let flags = &control.0;
        let mut delay = 1;
        while !flags.stop.load(Ordering::Acquire) {
            let mut stage = "机况暂存路径无效";
            *flags.activity.lock().unwrap() = Default::default();
            // No storage or collection work in the child's heartbeat/write path.
            let failure = tokio::select! {
                done = supervise(&store, &profile, flags, &mut stage) => done,
                _ = activity::refresh(&store, &profile, flags, &wind) => unreachable!(),
            };
            *flags.fault.lock().unwrap() = if failure.is_err() { Some(stage) } else { None };
            flags.saving_failed.store(false, Ordering::Release);
            flags.pid.store(0, Ordering::Release);
            *flags.apps.lock().unwrap() = Default::default();
            flags.settings_ready.store(false, Ordering::Release);
            if flags.sampling.swap(false, Ordering::AcqRel) {
                delay = 1;
            }
            if flags.stop.load(Ordering::Acquire) {
                break;
            }
            flags.failed.store(true, Ordering::Release);
            tokio::select! {
                _ = flags.cancel_retry.notified() => return,
                _ = tokio::time::sleep(std::time::Duration::from_secs(delay)) => {}
            }
            delay = (delay * 2).min(60);
        }
    }));
    service
}
