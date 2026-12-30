//! The recording process can outlive any number of HTTP listeners. Keep the
//! original process handle and one exact publication for each logical request.
use super::*;
use space_platform::change::Change;
use std::sync::{Mutex, OnceLock};
use windows_sys::Win32::Foundation::WAIT_TIMEOUT;

struct Verification {
    endpoint: Endpoint,
    health: OnceLock<Result<(), String>>,
}

// Observe directory changes only when using this cache. No thread, timer or
// callback. The handle is latched, not reset underneath concurrent readers.
struct Cached {
    check: Arc<Verification>,
    changes: Option<Change>,
}

pub(super) struct Web<'a> {
    session: &'a Session,
    check: Arc<Verification>,
}

pub(super) struct Session {
    pub(super) process: Child,
    pub(super) profile: PathBuf,
    verification: Mutex<Option<Cached>>,
    #[cfg(test)]
    reads: std::sync::atomic::AtomicUsize,
}
impl Session {
    pub(super) fn new(process: Child, profile: PathBuf) -> Self {
        Self {
            process,
            profile,
            verification: Mutex::default(),
            #[cfg(test)]
            reads: Default::default(),
        }
    }

    pub(super) fn running(&self) -> bool {
        unsafe { WaitForSingleObject(self.process.as_raw_handle() as isize, 0) == WAIT_TIMEOUT }
    }

    fn published(&self) -> Result<Endpoint> {
        ensure!(self.running(), "迹录已退出");
        #[cfg(test)]
        self.reads
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        publication(&self.profile, self.process.id())
    }

    fn invalidate(&self, old: &Arc<Verification>) {
        let mut current = self.verification.lock().unwrap_or_else(|e| e.into_inner());
        if current.as_ref().is_some_and(|v| Arc::ptr_eq(&v.check, old)) {
            *current = None;
        }
    }

    fn current(&self) -> Result<Arc<Verification>> {
        ensure!(self.running(), "迹录已退出");
        let before = {
            let cache = self.verification.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(entry) = &*cache {
                if entry.changes.as_ref().is_some_and(Change::unchanged) {
                    return Ok(entry.check.clone());
                }
            }
            cache.as_ref().map(|v| v.check.clone())
        };
        // Cover the entire read. If notifications are unavailable never trust a
        // cached address without checking the publication again.
        // SpaceData publishes by atomic rename and withdraws by deletion.
        // Ignore delayed timestamp updates and ordinary writes to sibling files.
        let changes = Change::open(&self.profile.join("Runtime"), false).ok();
        let endpoint = self.published().inspect_err(|_| {
            if let Some(old) = &before {
                self.invalidate(old);
            }
        })?;
        let mut cache = self.verification.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(active) = cache.as_mut() {
            let unchanged = before
                .as_ref()
                .is_some_and(|v| Arc::ptr_eq(v, &active.check));
            if active.check.endpoint == endpoint {
                // Unrelated files can also change. Keep the verified listener.
                if unchanged {
                    active.changes = changes;
                }
                return Ok(active.check.clone());
            }
            ensure!(unchanged, "迹录网页已切换");
        } else {
            ensure!(before.is_none(), "迹录网页已失效");
        }
        let check = Arc::new(Verification {
            endpoint,
            health: OnceLock::new(),
        });
        *cache = Some(Cached {
            check: check.clone(),
            changes,
        });
        Ok(check)
    }

    pub(super) fn web(&self) -> Result<Web<'_>> {
        let check = self.current()?;
        let web = Web {
            session: self,
            check,
        };
        if let Err(error) = web
            .check
            .health
            .get_or_init(|| health(&web.check.endpoint).map_err(|e| e.to_string()))
        {
            self.invalidate(&web.check);
            anyhow::bail!("{error}");
        }
        web.validate()?;
        Ok(web)
    }

    pub(super) fn query<T: serde::de::DeserializeOwned>(
        &self,
        request: &str,
        limit: u64,
    ) -> Result<T> {
        self.web()?.query(request, limit)
    }
}

impl Web<'_> {
    pub(super) fn endpoint(&self) -> &Endpoint {
        &self.check.endpoint
    }

    pub(super) fn validate(&self) -> Result<()> {
        ensure!(
            Arc::ptr_eq(&self.session.current()?, &self.check),
            "迹录网页已切换"
        );
        Ok(())
    }

    pub(super) fn query<T: serde::de::DeserializeOwned>(
        &self,
        request: &str,
        limit: u64,
    ) -> Result<T> {
        self.query_for(request, limit, Duration::from_secs(4))
    }

    pub(super) fn query_for<T: serde::de::DeserializeOwned>(
        &self,
        request: &str,
        limit: u64,
        timeout: Duration,
    ) -> Result<T> {
        self.validate()?;
        // Never replay a POST automatically. A late response cannot overwrite
        // current values or invalidate a newer verification of the same URL.
        let result = super::query(self.endpoint(), request, limit, timeout).and_then(|data| {
            self.validate()?;
            Ok(data)
        });
        result.inspect_err(|_| self.session.invalidate(&self.check))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::BufRead, net::TcpListener, process::Stdio};

    #[test]
    fn session_child() {
        if std::env::var_os("SPACE_SESSION_FIXTURE").is_some() {
            // Parent closes the pipe on wait or exit.
            let _ = std::io::stdin().read(&mut [0u8]);
        }
    }

    struct Fixture {
        session: Session,
        file: PathBuf,
    }
    impl Fixture {
        fn new() -> Self {
            let profile = std::env::temp_dir().join(space_platform::random_id().unwrap());
            fs::create_dir_all(profile.join("Runtime")).unwrap();
            let child = Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "service::session::tests::session_child"])
                .env("SPACE_SESSION_FIXTURE", "1")
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .spawn()
                .unwrap();
            Self {
                file: profile.join("Runtime/activity.json"),
                session: Session::new(child, profile),
            }
        }
        fn publish(&self, listener: &TcpListener, generation: &str) -> String {
            let data = serde_json::json!({
                "engine":"rust", "pid":self.session.process.id(),
                "profile":space_protocol::id(&self.session.profile),
                "url":format!("http://{}", listener.local_addr().unwrap()),
                "generation":generation,
            })
            .to_string();
            let stage = self.file.with_extension("tmp");
            fs::write(&stage, &data).unwrap();
            fs::rename(stage, &self.file).unwrap();
            data
        }
        fn verify(&self, listener: &TcpListener, health: &str) -> Result<Web<'_>> {
            thread::scope(|scope| {
                let lookup = scope.spawn(|| self.session.web());
                respond(accept(listener, "GET /health"), health);
                lookup.join().unwrap()
            })
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = self.session.process.wait();
            let _ = fs::remove_file(&self.file);
            let _ = fs::remove_dir(self.session.profile.join("Runtime"));
            let _ = fs::remove_dir(&self.session.profile);
        }
    }

    fn listener() -> TcpListener {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        server.set_nonblocking(true).unwrap();
        server
    }
    fn accept(server: &TcpListener, request: &str) -> TcpStream {
        let start = Instant::now();
        let mut tcp = loop {
            match server.accept() {
                Ok((tcp, _)) => break tcp,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    assert!(
                        start.elapsed() < Duration::from_secs(4),
                        "missing {request}"
                    );
                    thread::sleep(Duration::from_millis(1));
                }
                Err(e) => panic!("{e}"),
            }
        };
        tcp.set_nonblocking(false).unwrap();
        tcp.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let mut lines = std::io::BufReader::new(&mut tcp)
            .lines()
            .map(Result::unwrap);
        assert_eq!(lines.next().unwrap(), format!("{request} HTTP/1.1"));
        let headers: Vec<_> = lines.take_while(|s| !s.is_empty()).collect();
        let address = server.local_addr().unwrap();
        assert!(headers.contains(&format!("Host: {address}")));
        assert!(headers.contains(&format!("Origin: http://{address}")));
        assert_eq!(
            headers
                .iter()
                .filter(|h| h
                    .to_ascii_lowercase()
                    .starts_with("x-spacedata-generation: "))
                .count(),
            1
        );
        tcp
    }
    fn respond(tcp: TcpStream, body: &str) {
        let data = serde_json::from_str::<serde_json::Value>(body).unwrap();
        reply(tcp, body, data["generation"].as_str().unwrap_or("first"));
    }

    fn reply(mut tcp: TcpStream, body: &str, generation: &str) {
        write!(
            tcp,
            "HTTP/1.1 200 OK\r\nX-SpaCeData-Generation: {generation}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
    }

    #[test]
    fn concurrent_queries_share_health_and_never_resend_a_failed_post() {
        let mut f = Fixture::new();
        let server = listener();
        let data = f.publish(&server, "first");
        let session = &f.session;
        let old = thread::scope(|scope| {
            let first = scope.spawn(|| session.web().unwrap());
            let health = accept(&server, "GET /health");
            assert!(session.verification.try_lock().is_ok());
            let second = scope.spawn(|| session.web().unwrap());
            respond(health, &data);
            let web = first.join().unwrap();
            assert!(Arc::ptr_eq(&web.check, &second.join().unwrap().check));
            let failed = scope.spawn(|| session.query::<u32>("POST /fail", 1024));
            drop(accept(&server, "POST /fail"));
            assert!(failed.join().unwrap().is_err());
            web
        });
        assert!(server.accept().is_err());
        let fresh = f.verify(&server, &data).unwrap();
        assert!(!Arc::ptr_eq(&old.check, &fresh.check));
        session.invalidate(&old.check);
        assert!(Arc::ptr_eq(&fresh.check, &session.web().unwrap().check));
        fs::remove_file(&f.file).unwrap();
        assert!(session.query::<u32>("GET /withdrawn", 1024).is_err());
        assert!(fresh.validate().is_err());
        assert!(server.accept().is_err());
        fs::write(&f.file, data).unwrap();
        assert!(f.session.process.wait().unwrap().success());
        assert!(f.session.web().is_err());
    }

    #[test]
    fn same_port_restart_discards_late_reply_and_preserves_new_generation() {
        let f = Fixture::new();
        let server = listener();
        let data = f.publish(&server, "first");
        let old = f.verify(&server, &data).unwrap();
        thread::scope(|scope| {
            let pending = scope.spawn(|| old.query::<u32>("POST /pending", 1024));
            let late = accept(&server, "POST /pending");
            let next = f.publish(&server, "second");
            assert!(f.verify(&server, &data).is_err(), "wrong health generation");
            let current = f.verify(&server, &next).unwrap();
            respond(late, "12");
            assert!(pending.join().unwrap().is_err());
            assert!(old.query::<u32>("POST /stale", 1024).is_err());
            assert!(Arc::ptr_eq(&current.check, &f.session.web().unwrap().check));
            let read = scope.spawn(|| f.session.query::<u32>("GET /current", 1024));
            reply(accept(&server, "GET /current"), "23", "second");
            assert_eq!(read.join().unwrap().unwrap(), 23);
        });
        assert!(server.accept().is_err());
    }

    #[test]
    fn port_change_during_health_does_not_block_or_evict_the_new_listener() {
        let f = Fixture::new();
        let first = listener();
        let second = listener();
        let prior = f.publish(&first, "first");
        thread::scope(|scope| {
            let pending = scope.spawn(|| f.session.web());
            let late = accept(&first, "GET /health");
            let next = f.publish(&second, "second");
            let current = f.verify(&second, &next).unwrap();
            respond(late, &prior);
            assert!(pending.join().unwrap().is_err());
            assert!(Arc::ptr_eq(&current.check, &f.session.web().unwrap().check));
            assert_eq!(
                current.endpoint().url,
                format!("http://{}", second.local_addr().unwrap())
            );
        });
    }

    #[test]
    fn stable_queries_and_multiple_chunks_read_one_publication() {
        let f = Fixture::new();
        let server = listener();
        let data = f.publish(&server, "first");
        // Keep the requesting worker alive for the whole observation.
        // Terminating the thread that opened a Windows change notification
        // can signal its handle, legitimately forcing another read.
        let web = thread::scope(|scope| {
            let responses = scope.spawn(|| {
                respond(accept(&server, "GET /health"), &data);
                for _ in 0..3 {
                    respond(accept(&server, "GET /one"), "23");
                }
                for _ in 0..3 {
                    respond(accept(&server, "GET /chunk"), "7");
                }
            });
            let web = f.session.web().unwrap();
            for _ in 0..3 {
                assert_eq!(f.session.query::<u32>("GET /one", 1024).unwrap(), 23);
            }
            for _ in 0..3 {
                assert_eq!(web.query::<u32>("GET /chunk", 1024).unwrap(), 7);
            }
            responses.join().unwrap();
            web
        });
        assert_eq!(
            f.session.reads.load(std::sync::atomic::Ordering::Relaxed),
            1
        );
        // A sibling file must not retire the verified listener.
        let sibling = f.file.with_extension("pending");
        fs::write(&sibling, []).unwrap();
        web.validate().unwrap();
        fs::remove_file(sibling).unwrap();
    }

    #[test]
    fn a_matching_response_header_does_not_prove_the_listener_is_still_active() {
        let f = Fixture::new();
        let server = listener();
        let original = f.publish(&server, "first");
        let web = f.verify(&server, &original).unwrap();
        thread::scope(|scope| {
            let pending = scope.spawn(|| web.query::<u32>("GET /slow", 1024));
            let late = accept(&server, "GET /slow");
            let fresh = f.publish(&server, "second");
            respond(late, "21");
            assert!(pending.join().unwrap().is_err());
            let next = f.verify(&server, &fresh).unwrap();
            let pending = scope.spawn(move || next.query::<u32>("GET /old", 1024));
            respond(accept(&server, "GET /old"), "8");
            assert!(pending.join().unwrap().is_err());
        });
    }

    #[test]
    fn same_generation_reverified_drops_old_success() {
        let f = Fixture::new();
        let server = listener();
        let original = f.publish(&server, "first");
        let web = f.verify(&server, &original).unwrap();
        thread::scope(|scope| {
            let pending = scope.spawn(|| web.query::<u32>("GET /slow", 1024));
            let late = accept(&server, "GET /slow");
            f.session.invalidate(&web.check);
            let fresh = f.verify(&server, &original).unwrap();
            respond(late, "50");
            assert!(pending.join().unwrap().is_err());
            fresh.validate().unwrap();
        });
    }

    #[test]
    fn lost_probe_reconnects_but_a_successful_browser_launch_is_final() {
        let f = Fixture::new();
        let first = listener();
        let second = listener();
        let original = f.publish(&first, "first");
        let (_sender, stop) = tokio::sync::watch::channel(false);
        let mut opened = None;
        thread::scope(|scope| {
            let task = scope.spawn(|| {
                show_with(
                    &f.session,
                    Page::Writing,
                    &mut opened,
                    &stop,
                    Visit::new(None),
                    |url| {
                        assert_eq!(
                            url,
                            format!("http://{}/#writing-history", second.local_addr().unwrap())
                        );
                        fs::remove_file(&f.file).unwrap();
                        Ok(())
                    },
                )
            });
            respond(accept(&first, "GET /health"), &original);
            let lost = accept(&first, "POST /api/tab/find");
            let next = f.publish(&second, "second");
            drop(lost);
            respond(accept(&second, "GET /health"), &next);
            reply(accept(&second, "POST /api/tab/find"), "null", "second");
            task.join().unwrap().unwrap();
        });
        assert_eq!(opened.unwrap().0.generation, "second");
        assert!(first.accept().is_err() && second.accept().is_err());
    }

    #[test]
    fn lost_navigation_receipt_is_not_a_new_probe_or_browser_launch() {
        let f = Fixture::new();
        let server = listener();
        let data = f.publish(&server, "first");
        let web = f.verify(&server, &data).unwrap();
        thread::scope(|scope| {
            let finish = scope.spawn(|| {
                tabs::finish(
                    &web,
                    "abcdef012345",
                    "writing-history",
                    tabs::Handoff::Activated,
                )
            });
            drop(accept(
                &server,
                "POST /api/tab/finish?tab=abcdef012345&section=writing-history",
            ));
            assert!(finish.join().unwrap().is_err());
        });
        assert!(server.accept().is_err());
        let web = f.verify(&server, &data).unwrap();
        thread::scope(|scope| {
            let finish =
                scope.spawn(|| tabs::finish(&web, "abcdef012345", "", tabs::Handoff::Activated));
            drop(accept(
                &server,
                "POST /api/tab/finish?tab=abcdef012345&section=",
            ));
            assert!(matches!(
                finish.join().unwrap(),
                Ok(tabs::Handoff::Activated)
            ));
        });
    }

    #[test]
    fn a_located_background_tab_is_neither_missing_nor_focused() {
        let f = Fixture::new();
        let server = listener();
        let data = f.publish(&server, "first");
        let web = f.verify(&server, &data).unwrap();
        thread::scope(|scope| {
            let finish = scope.spawn(|| {
                tabs::finish(
                    &web,
                    "abcdef012345",
                    "writing-history",
                    tabs::Handoff::Background,
                )
            });
            reply(
                accept(
                    &server,
                    "POST /api/tab/finish?tab=abcdef012345&section=writing-history",
                ),
                "true",
                "first",
            );
            assert!(matches!(
                finish.join().unwrap(),
                Ok(tabs::Handoff::Background)
            ));
        });
        assert!(server.accept().is_err());
    }

    #[test]
    fn overview_wakes_with_a_closed_channel_without_a_child_or_publication() {
        use windows_sys::Win32::UI::WindowsAndMessaging::{PeekMessageW, MSG, PM_REMOVE};
        let f = Fixture::new();
        // HWND 0 addresses only this test thread's private message queue.
        let wake = WM_APP + 510;
        let received = || unsafe {
            let mut message: MSG = std::mem::zeroed();
            PeekMessageW(&mut message, 0, wake, wake, PM_REMOVE) != 0
        };
        assert!(!received());
        for connected in [false, true] {
            let (reply, result) = mpsc::channel();
            let job = overview::Job {
                reply,
                wake: (0, wake),
            };
            if connected {
                job.run(&f.session);
            } else {
                job.complete(None);
            }
            assert!(received());
            assert!(matches!(
                result.try_recv(),
                Err(mpsc::TryRecvError::Disconnected)
            ));
            assert!(!received());
        }
    }
}
