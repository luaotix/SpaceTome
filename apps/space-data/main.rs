#![windows_subsystem = "windows"]
use anyhow::{anyhow, bail, ensure, Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use space_platform::random_id;
use std::{
    fs,
    path::{Path, PathBuf},
};
mod api;
mod clip;
mod clipboard_stats;
mod db;
mod devices;
mod facts;
mod first_run;
mod icons;
mod inventory;
mod jobs;
mod lifetime;
mod maintenance;
mod monitor;
mod paths;
mod protection;
mod queries;
mod receipts;
mod space_sound;
mod tabs;
mod wait;
mod web_listener;
use space_core::strict;
mod wind;
mod words;
mod writing;

use space_transport as ipc;
use std::{
    os::windows::{fs::OpenOptionsExt, io::AsHandle},
    time::Duration,
};
use tokio::net::windows::named_pipe::NamedPipeServer;

async fn commit_batch(store: &db::Store, raw: Vec<u8>) -> ipc::Ack {
    use facts::BatchOutcome::{AlreadyApplied, Applied};
    // Store::write_activity returns only after COMMIT. A retry after a lost reply
    // must receive the same acknowledgement as the first successful write.
    match store
        .write_activity(move |c| facts::apply_batch(c, &raw))
        .await
    {
        Ok(Applied | AlreadyApplied) => ipc::Ack::Confirmed,
        Err(_) => ipc::Ack::Unconfirmed,
    }
}

async fn receive_batch(mut pipe: NamedPipeServer, store: db::Store) {
    use space_platform::pipe::verify_client;
    use space_storage::install::Module;
    let Ok(me) = std::env::current_exe() else {
        return;
    };
    let recorder = verify_client(pipe.as_handle(), &Module::SpaceTome.companion(&me)).is_ok();
    // The separate transfer process can probe recovery, never supply facts.
    if !recorder && verify_client(pipe.as_handle(), &me).is_err() {
        return;
    }
    let ack = match ipc::read_input(&mut pipe).await {
        Ok(ipc::InputRequest::Batch(raw)) if recorder => commit_batch(&store, raw).await,
        // Exercise the real writer queue and BEGIN IMMEDIATE / COMMIT.
        // A probe has no facts, journal entry or activity revision.
        Ok(ipc::InputRequest::Probe) => match store.write(|_| Ok(())).await {
            Ok(()) => ipc::Ack::Confirmed,
            Err(_) => ipc::Ack::Unconfirmed,
        },
        _ => ipc::Ack::Unconfirmed,
    };
    ipc::write_ack(&mut pipe, ack).await;
}
async fn serve_input(
    first: NamedPipeServer,
    profile: PathBuf,
    store: db::Store,
    mut stopped: tokio::sync::watch::Receiver<bool>,
) -> Result<()> {
    let mut listener = ipc::Listener::started(&profile, ipc::Pipe::SpaceInput, first);
    let mut connections = tokio::task::JoinSet::new();
    loop {
        tokio::select! {
            _ = stopped.changed() => break,
            _ = connections.join_next(), if !connections.is_empty() => {},
            pipe = listener.accept(), if connections.len() < 8 => {
                connections.spawn(receive_batch(pipe, store.clone()));
            }
        }
    }
    drop(listener);
    while connections.join_next().await.is_some() {}
    Ok(())
}
struct Parent(Option<space_platform::process::Process>);
impl Parent {
    fn open(args: &[String]) -> Result<Self> {
        if args.is_empty() {
            return Ok(Self(None));
        }
        let pid = args[1].parse::<u32>()?;
        let p = space_platform::process::Process::watch(pid).context("父进程不可用")?;
        Ok(Self(Some(p)))
    }
    fn gone(&self) -> bool {
        self.0.as_ref().is_some_and(|p| !p.running())
    }
}
async fn run() -> Result<()> {
    let exe = std::env::current_exe()?;
    let base = exe.parent().unwrap();
    let mut args = std::env::args().skip(1).collect::<Vec<_>>();
    if args == ["--initialize-desktop"] {
        return first_run::initialize(&exe, first_run::Mode::New);
    }
    if args == ["--upgrade-desktop"] {
        return first_run::initialize(&exe, first_run::Mode::Upgrade);
    }
    let profile = if args.len() >= 2 && args[0] == "--profile" {
        ensure!(!space_storage::daily_mode(), "隔离启动参数冲突");
        let root = paths::isolated(&args[1])?;
        args.drain(0..2);
        root
    } else {
        ensure!(
            args.first().is_some_and(|arg| arg == "--daily"),
            "需指定工作区"
        );
        args.remove(0);
        space_storage::workspace(base)?
    };
    let run = paths::at(&profile, &["Runtime"])?;
    let data = paths::at(&profile, &["Data", "SpaceData"])?;
    fs::create_dir_all(&run)?;
    if args.first().is_some_and(|s| s == "--transfer-ui") && space_storage::daily_mode() {
        return devices::open(&profile, &data);
    }
    if space_storage::daily_mode() && args.len() == 2 && args[0] == "--inspect-wind" {
        match devices::check_wind(&data, Path::new(&args[1])) {
            Ok(info) => println!("{info}"),
            Err(e) => {
                eprintln!("检查历史失败。{e}");
                return Err(e);
            }
        }
        return Ok(());
    }
    let _lease = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .open(paths::at(&run, &["activity.lock"])?)?;
    paths::database(&data, "SpaceData.db")?;
    words::file(&data)?;
    if !space_storage::daily_mode() && args.first().is_some_and(|s| s == "--devices") {
        return devices::command(&profile, &data, &args[1..]);
    }
    if maintenance::execute(&profile, &data, &args)? {
        return Ok(());
    }
    let parent = Parent::open(&args)?;
    // Jilu is optional. Resolve the route even when a web update is in progress.
    let web = if space_storage::daily_mode() {
        space_storage::install::root_for(&exe)
            .context("无效安装目录")?
            .join("Modules/Jilu")
    } else if base.join("web").is_dir() {
        base.join("web")
    } else {
        base.ancestors()
            .find(|x| x.join("web/dist").is_dir())
            .map(|x| x.join("web/dist").join(space_core::EDITION))
            .unwrap_or_else(|| base.join("web"))
    };
    let store = db::Store::new(&data, !space_storage::daily_mode())?;
    if space_storage::daily_mode() {
        // A postponed sweep must not prevent ordinary data collection.
        let _ = receipts::maintain(&store, &profile).await;
    }
    let pipe = ipc::server(&profile, ipc::Pipe::SpaceInput, true)?;
    let pid = std::process::id();
    let stop_file = paths::at(&run, &[&format!("activity-stop-{pid}")])?;
    let jobs = jobs::Jobs::default();
    let sensors = monitor::start(&store, &profile, parent.0.is_some(), jobs.wind.clone()).await;
    let audio = space_sound::Service::start(&store, parent.0.is_some()).await?;
    let app = api::App {
        store: store.clone(),
        web,
        profile: profile.clone(),
        jobs: jobs.clone(),
        monitor: sensors.control.clone(),
        sound: audio.control.clone(),
        panel: Default::default(),
        render: Default::default(),
        filters: Default::default(),
    };
    let (stop, quit) = tokio::sync::watch::channel(false);
    let clip_maintenance = clip::retention::Maintenance::default();
    let clip = parent.0.is_some().then(|| {
        tokio::spawn(clip::serve(
            profile.clone(),
            quit.clone(),
            clip_maintenance.clone(),
            store.clone(),
        ))
    });
    let mut pipes = tokio::spawn(serve_input(
        pipe,
        profile.clone(),
        store.clone(),
        quit.clone(),
    ));
    let mut http = tokio::spawn(web_listener::supervise(app, run, quit.clone()));
    let mut timer = tokio::time::interval(Duration::from_secs(
        60 * space_storage::protection::STATS_MINUTES,
    ));
    timer.tick().await;
    let mut versions = tokio::time::interval(Duration::from_secs(
        60 * space_storage::protection::PERSONAL_MINUTES,
    ));
    versions.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let cleanup =
        tokio::spawn(clip_maintenance.worker(profile.clone(), quit.clone(), jobs.cleanup.clone()));
    let stopped = lifetime::stopped(parent, stop_file.clone());
    tokio::pin!(stopped);
    let result = loop {
        tokio::select! {
            result = &mut stopped => break result,
            _=versions.tick()=>jobs.personal.start(protection::scheduled(profile.clone())),
            _=timer.tick()=>jobs.backup.start(maintenance::scheduled(store.clone(),profile.clone())),
            _=&mut pipes=>break Err(anyhow!("通信通道中断")),
        }
    };
    let _ = stop.send(true);
    if let Some(clip) = clip {
        let _ = clip.await;
    }
    let _ = cleanup.await;
    sensors.stop().await;
    audio.stop(&store).await;
    let _ = fs::remove_file(stop_file);
    if !pipes.is_finished() {
        let _ = pipes.await;
    }
    if !http.is_finished()
        && tokio::time::timeout(Duration::from_secs(6), &mut http)
            .await
            .is_err()
    {
        http.abort();
    }
    jobs.wait().await;
    store.stop().await;
    result
}
#[tokio::main(flavor = "multi_thread", worker_threads = 2)]
async fn service_main() -> Result<()> {
    run().await
}
fn main() {
    // A one-shot child needs no async service, web listener or window. The
    // offline restart probe owns a short-lived runtime on this thread.
    let result = if std::env::args_os()
        .skip(1)
        .eq(["--daily", space_storage::protection::recovery::WORKER])
    {
        devices::recovery::serve()
    } else {
        service_main()
    };
    if let Err(error) = result {
        if !space_storage::daily_mode() {
            eprintln!("迹录操作未完成 {error:#}");
        }
        std::process::exit(2);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn preserve_browser_origin_and_recover_from_busy_port() -> Result<()> {
        let run = crate::test_output::root().join(random_id()?);
        fs::create_dir_all(&run)?;
        fs::write(run.join("browser.port"), b"6000")?;
        let a = web_listener::bind(&run, true).await?;
        assert_ne!(a.local_addr()?.port(), 6000);
        let first = a.local_addr()?;
        assert!(first.ip().is_loopback());
        drop(a);
        let b = web_listener::bind(&run, true).await?;
        assert_eq!(first, b.local_addr()?);
        let c = web_listener::bind(&run, true).await?;
        assert_ne!(first, c.local_addr()?);
        assert_eq!(
            fs::read_to_string(run.join("browser.port"))?,
            c.local_addr()?.port().to_string()
        );
        Ok(())
    }
    fn batch(day: &str, seq: i64) -> Value {
        let mut times = [0i64; 24];
        times[22] = 2;
        json!({"session":"00112233445566778899aabbccddeeff","sequence":seq,"day":day,
            "hourKeys":times,"actions":[{"id":0,"side":1,"binding":"Space","count":1},{"id":5,"side":1,"binding":"D＋J","count":1}],
            "keys":{"D":1,"J":1},"physical":{"D":1,"J":1},"apps":{"test":{"keys":{"D":1,"J":1},"physical":{"D":1,"J":1}}}})
    }
    #[tokio::test]
    async fn acknowledgements_follow_commit_even_on_replay() -> Result<()> {
        use ipc::Ack::{Confirmed, Unconfirmed};
        let root = crate::test_output::root().join(random_id()?);
        let store = db::Store::new(&root, true)?;
        let raw = serde_json::to_vec(&batch("2026-09-14", 1))?;

        // Make the SQL statements succeed and the transaction fail only at COMMIT.
        store.write(|c| {
            c.execute_batch(
                "CREATE TEMP TABLE parent(id INTEGER PRIMARY KEY);
                 CREATE TEMP TABLE child(id INTEGER REFERENCES parent(id) DEFERRABLE INITIALLY DEFERRED);
                 CREATE TEMP TRIGGER fail_commit AFTER INSERT ON input_batches
                 BEGIN INSERT INTO child VALUES (1); END;"
            )?;
            Ok(())
        }).await?;
        assert_eq!(commit_batch(&store, raw.clone()).await, Unconfirmed);
        assert!(
            tokio::time::timeout(Duration::from_millis(25), store.readout.notified())
                .await
                .is_err()
        );
        store
            .write(|c| {
                c.execute_batch("DROP TRIGGER fail_commit;")?;
                Ok(())
            })
            .await?;
        assert_eq!(commit_batch(&store, raw.clone()).await, Confirmed);
        tokio::time::timeout(Duration::from_secs(1), store.readout.notified()).await?;
        assert_eq!(commit_batch(&store, raw.clone()).await, Confirmed);
        // Identical JSON data with a different byte stream is a collision.
        let mut changed = raw;
        changed.push(b' ');
        assert_eq!(commit_batch(&store, changed).await, Unconfirmed);
        let presses = store
            .read(|c| {
                Ok(c.query_row("SELECT left_presses FROM space_days", [], |r| {
                    r.get::<_, i64>(0)
                })?)
            })
            .await?;
        assert_eq!(presses, 1);
        store.stop().await;
        Ok(())
    }
    #[tokio::test]
    async fn out_of_range_actions_do_not_consume_receipts_or_block_the_next_write() -> Result<()> {
        use ipc::Ack::{Confirmed, Unconfirmed};
        let root = crate::test_output::root().join(random_id()?);
        let store = db::Store::new(&root, true)?;
        let normal = batch("2026-02-04", 1);
        for i in 0..2 {
            for n in [i64::MAX, space_core::jilu::MAX, i32::MAX as i64, 0, -1] {
                let mut data = normal.clone();
                data["actions"][i]["count"] = json!(n);
                assert_eq!(
                    commit_batch(&store, serde_json::to_vec(&data)?).await,
                    Unconfirmed
                );
            }
        }
        assert_eq!(
            commit_batch(&store, serde_json::to_vec(&normal)?).await,
            Confirmed
        );
        store
            .write(|c| {
                c.execute(
                    "UPDATE shortcut_bindings SET presses=?1",
                    [space_core::jilu::MAX],
                )?;
                Ok(())
            })
            .await?;
        let next = serde_json::to_vec(&batch("2026-02-04", 2))?;
        assert_eq!(commit_batch(&store, next.clone()).await, Unconfirmed);
        store
            .write(|c| {
                assert_eq!(
                    c.query_row("SELECT left_presses FROM space_days", [], |r| r
                        .get::<_, i64>(0))?,
                    1
                );
                c.execute("UPDATE shortcut_bindings SET presses=1", [])?;
                Ok(())
            })
            .await?;
        assert_eq!(commit_batch(&store, next).await, Confirmed);
        store.stop().await;
        Ok(())
    }
    #[tokio::test]
    async fn remapped_tools_keep_their_ids_and_physical_keys() -> Result<()> {
        let root = crate::test_output::root().join(random_id()?);
        let db = db::Store::new(&root, true)?;
        for (i, (id, key)) in [(50, "F3"), (50, "F2"), (40, "F3"), (54, "F12"), (55, "F8")]
            .into_iter()
            .enumerate()
        {
            let mut msg = batch("2026-09-14", i as i64 + 1);
            msg["actions"][1] = json!({"id":id,"side":1,"binding":key,"count":1});
            db.write(move |c| facts::apply_batch(c, &serde_json::to_vec(&msg)?))
                .await?;
        }
        let snap = db
            .read(|c| queries::snapshot(c, false, true, true, 0, 0))
            .await?;
        assert_eq!(snap["actionLabels"]["50"]["key"], "F2 / F3");
        assert_eq!(snap["actionLabels"]["40"]["key"], "F3");
        assert_eq!(snap["actionLabels"]["54"]["key"], "F12");
        assert_eq!(snap["actionLabels"]["55"]["key"], "F8");
        let list = snap["sources"]["space"]["actions"].as_array().unwrap();
        assert_eq!(list.iter().find(|a| a["id"] == 50).unwrap()["left"], 2);
        db.stop().await;
        Ok(())
    }
    #[tokio::test]
    async fn atomic_day_batches() -> Result<()> {
        use facts::BatchOutcome::{AlreadyApplied, Applied};
        let root = crate::test_output::root().join(random_id()?);
        let db = db::Store::new(&root, true)?;
        let day = "2026-09-14";
        let first = batch(day, 1);
        let commit =
            |msg: Value| db.write(move |c| facts::apply_batch(c, &serde_json::to_vec(&msg)?));
        assert_eq!(commit(first.clone()).await?, Applied);
        assert_eq!(commit(first.clone()).await?, AlreadyApplied);
        let mut collision = first.clone();
        collision["injected"] = json!(2);
        assert!(commit(collision).await.is_err());
        let mut bad = batch(day, 2);
        bad["hourKeys"][22] = json!(3);
        assert!(commit(bad).await.is_err());
        assert_eq!(commit(batch(day, 2)).await?, Applied);
        assert_eq!(commit(batch("2026-09-15", 3)).await?, Applied);
        db.stop().await;
        let db = db::Store::new(&root, false)?;
        let snap = db
            .read(|c| queries::snapshot(c, false, true, true, 0, 0))
            .await?;
        let first_day = &snap["sources"]["keystats"]["days"][0];
        assert_eq!(first_day["keyPresses"], 4);
        assert_eq!(first_day["appStats"]["test"]["KeyPresses"], 4);
        assert_eq!(
            snap["sources"]["space"]["days"][0]["triggerLetters"],
            json!({"D":2,"J":2})
        );
        assert_eq!(snap["sources"]["space"]["days"][1]["left"], 1);
        assert_eq!(snap["sources"]["space"]["actions"][0]["left"], 3);
        assert_eq!(
            db.read(|c| queries::source(c, "keystats", false, 3))
                .await?["source"]["days"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            db.read(|c| queries::keyboard(c, day, day, vec!["test".into()]))
                .await?["days"][0]["appStats"]["test"]["KeyPresses"],
            4
        );
        db.stop().await;
        Ok(())
    }
}

space_core::mark_edition!();

#[cfg(test)]
#[path = "../../tests/output.rs"]
mod test_output;
