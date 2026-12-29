//! SpaceData owns the store and samplers for its whole lifetime. Only the
//! listener, its advertised origin and its tab handoff belong to a web run.
use super::*;
mod peer;
use std::{future::IntoFuture, io, net::SocketAddr, sync::Arc, time::Instant};
use tokio::{
    net::{TcpListener, TcpStream},
    sync::{oneshot, watch},
};

pub(crate) struct Origin {
    pub authority: String,
    pub generation: String,
    pub tabs: tabs::Tabs,
}

// The service lease is exclusive. Runs never overlap, even when publication
// fails, the server unwinds or an old connection outlives the drain deadline.
struct Published {
    path: PathBuf,
    origin: Arc<Origin>,
}
impl Published {
    fn new(run: &Path, profile: &Path, addr: SocketAddr) -> Result<Self> {
        let path = paths::at(run, &["activity.json"])?;
        let generation = random_id()?;
        let tmp = paths::at(run, &[&format!("activity-{generation}.tmp")])?;
        let info = json!({"pid":std::process::id(),"url":format!("http://{addr}"),
            "profile":space_protocol::id(profile), "generation":generation});
        let mut file = fs::File::create_new(&tmp)?;
        let publish = move || -> Result<()> {
            serde_json::to_writer(&mut file, &info)?;
            file.sync_all()?;
            drop(file);
            Ok(())
        };
        if let Err(e) = publish().and_then(|_| Ok(fs::rename(&tmp, &path)?)) {
            let _ = fs::remove_file(tmp);
            return Err(e);
        }
        Ok(Self {
            path,
            origin: Arc::new(Origin {
                authority: addr.to_string(),
                generation,
                tabs: Default::default(),
            }),
        })
    }
}
impl Drop for Published {
    fn drop(&mut self) {
        self.origin.tabs.stop();
        let _ = fs::remove_file(&self.path);
    }
}

// Axum normally retries every accept error on the same socket forever.
// A bad client doesn't require a new listener. A broken socket does.
struct Socket(TcpListener, Option<oneshot::Sender<()>>);
impl axum::serve::Listener for Socket {
    type Io = TcpStream;
    type Addr = SocketAddr;
    fn local_addr(&self) -> io::Result<SocketAddr> {
        self.0.local_addr()
    }
    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        use io::ErrorKind::{ConnectionAborted, ConnectionRefused, ConnectionReset, Interrupted};
        loop {
            match self.0.accept().await {
                Ok((stream, client)) => {
                    let Ok(local) = stream.local_addr() else {
                        continue;
                    };
                    // Only new connections need a process check. Never cache a
                    // decision by port or PID, both of which Windows may reuse.
                    let verified =
                        tokio::task::spawn_blocking(move || peer::allowed(local, client)).await;
                    if matches!(verified, Ok(true)) {
                        return (stream, client);
                    }
                }
                Err(e)
                    if matches!(
                        e.kind(),
                        ConnectionAborted | ConnectionReset | ConnectionRefused | Interrupted
                    ) =>
                {
                    continue
                }
                Err(_) => {
                    if let Some(failed) = self.1.take() {
                        let _ = failed.send(());
                    }
                    return std::future::pending().await;
                }
            }
        }
    }
}

// Only a synthetic installation on a noninteractive window station can
// inject a failed bind or end the running listener. No production timer.
async fn inject(flag: Option<&Path>) {
    let Some(file) = flag else {
        return std::future::pending().await;
    };
    while !file.exists() {
        tokio::time::sleep(Duration::from_millis(80)).await;
    }
}

async fn once(
    app: Arc<api::App>,
    run: &Path,
    mut quit: watch::Receiver<bool>,
    flag: Option<&Path>,
) -> Result<()> {
    if *quit.borrow() {
        return Ok(());
    }
    ensure!(!flag.is_some_and(Path::exists), "隔离测试暂停网页监听");
    let listener = bind(
        run,
        space_storage::daily_mode() || app.profile.ends_with("Trial"),
    )
    .await?;
    let published = Published::new(run, &app.profile, listener.local_addr()?)?;
    let router = api::router(app, published.origin.clone());
    let (failed, broken) = oneshot::channel();
    let (close, closing) = oneshot::channel::<()>();
    let server = axum::serve(Socket(listener, Some(failed)), router)
        .with_graceful_shutdown(async move {
            let _ = closing.await;
        })
        .into_future();
    tokio::pin!(server);
    tokio::select! {
        result = &mut server => return Ok(result?),
        _ = quit.changed() => {},
        _ = broken => {},
        _ = inject(flag) => {},
    }
    // Withdraw before draining. Late requests and replies cannot be mistaken
    // for a new session, even if the same port is immediately reused.
    drop(published);
    let _ = close.send(());
    let _ = tokio::time::timeout(Duration::from_secs(4), server).await;
    Ok(())
}

pub(super) async fn supervise(app: api::App, run: PathBuf, mut quit: watch::Receiver<bool>) {
    let flag = (space_storage::isolated_station()
        && std::env::var("SPACE_TEST_MONITOR").as_deref() == Ok("synthetic")
        && std::env::var("SPACE_TEST_HTTP").as_deref() == Ok("recovery"))
    .then(|| run.join("http-disabled"));
    let app = Arc::new(app);
    let mut delay = 1;
    let mut attempts = tokio::task::JoinSet::new();
    while !*quit.borrow() {
        if let Ok(file) = paths::at(&run, &["activity.json"]) {
            let _ = fs::remove_file(file);
        }
        let start = Instant::now();
        let (app, run, stop, flag) = (app.clone(), run.clone(), quit.clone(), flag.clone());
        attempts.spawn(async move { once(app, &run, stop, flag.as_deref()).await });
        // A failed bind, publication error or panic in this run is local to
        // the web service. JoinSet also cancels the run if we are dropped.
        let _ = attempts.join_next().await;
        if *quit.borrow() {
            break;
        }
        if start.elapsed() >= Duration::from_secs(30) {
            delay = 1;
        }
        tokio::select! {
            _ = quit.changed() => break,
            _ = tokio::time::sleep(Duration::from_secs(delay)) => {}
        }
        delay = (delay * 2).min(8);
    }
}

// HTTPS and HTTP clients reject certain TCP ports before sending a
// request. Windows can also allocate one of these as an ephemeral port.
// https://fetch.spec.whatwg.org/#port-blocking
fn browser_port(port: u16) -> bool {
    port >= 1024
        && !matches!(
            port,
            1719 | 1720 | 1723 | 2049 | 3659 | 4045 | 4190 | 5060 | 5061 | 6000 | 6566 | 6665
                ..=6669 | 6679 | 6697 | 10080
        )
}

#[test]
fn browser_blocks_service_ports() {
    for port in [0, 80, 1023, 2049, 4190, 6000, 6665, 6667, 6669, 6697, 10080] {
        assert!(!browser_port(port));
    }
    for port in [1024, 6001, 6670, 8080, 10081, 53165] {
        assert!(browser_port(port));
    }
}

/// Chrome scopes local settings (including writing drafts) to an origin.
/// Reuse only the remembered port on the IPv4 loopback, never a supplied host.
pub(super) async fn bind(run: &Path, reuse: bool) -> Result<tokio::net::TcpListener> {
    use std::net::Ipv4Addr;
    let file = paths::at(run, &["browser.port"])?;
    if reuse {
        let preferred = paths::read(&file, 16)
            .ok()
            .and_then(|raw| String::from_utf8(raw).ok())
            .and_then(|s| s.trim().parse::<u16>().ok())
            .filter(|p| browser_port(*p));
        if let Some(port) = preferred {
            if let Ok(listener) = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await {
                return Ok(listener);
            }
        }
    }
    // Port contention must not block data collection. Remember the actual
    // successful endpoint using an independent atomic file.
    // Keep rejected sockets until selection finishes so bind(0) cannot
    // immediately return the same port. No timer, scan or fixed fallback.
    let mut skipped = Vec::new();
    let listener = loop {
        let next = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        if browser_port(next.local_addr()?.port()) {
            break next;
        }
        ensure!(skipped.len() < 24, "未分配到浏览器可用的本机端口");
        skipped.push(next);
    };
    drop(skipped);
    if reuse {
        let port = listener.local_addr()?.port().to_string();
        let tmp = paths::at(run, &[&format!("browser-{}.tmp", random_id()?)])?;
        let save = || -> std::io::Result<()> {
            use std::io::Write;
            let mut next = fs::File::create_new(&tmp)?;
            next.write_all(port.as_bytes())?;
            next.sync_all()?;
            drop(next);
            fs::rename(&tmp, &file)
        };
        if save().is_err() {
            let _ = fs::remove_file(tmp);
        }
    }
    Ok(listener)
}
