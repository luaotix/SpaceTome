use super::*;
use axum::body::{to_bytes, Body};
use std::{future::Future, pin::pin, task::Waker};

const HEADER: &str = "X-SpaceData-Generation";
const CURRENT: &str = "0123456789abcdef0123456789abcdef";
const HOST: &str = "127.0.0.1:52301";

async fn fixture() -> Result<Web> {
    let profile = crate::test_output::root().join(random_id()?);
    let store = db::Store::new(&profile, true)?;
    let app = App {
        sound: space_sound::Service::start(&store, false).await?.control,
        store,
        web: profile.join("web"),
        profile,
        jobs: Default::default(),
        monitor: Default::default(),
        panel: Default::default(),
        render: Default::default(),
        filters: Default::default(),
    };
    let origin = web_listener::Origin {
        authority: HOST.into(),
        generation: CURRENT.into(),
        tabs: Default::default(),
    };
    Ok((Arc::new(app), Arc::new(origin)))
}

fn post(path: &str) -> Request {
    let body = match path {
        "/api/writing/day" => Body::from(
            json!({"version":1, "date":"2025-05-01", "words":573,
                "durationMinutes":null, "expected":null})
            .to_string(),
        ),
        _ => Body::empty(),
    };
    axum::http::Request::post(path)
        .header(header::HOST, HOST)
        .header(header::ORIGIN, format!("http://{HOST}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(body)
        .unwrap()
}

fn poll_once(future: std::pin::Pin<&mut impl Future>) {
    let mut cx = std::task::Context::from_waker(Waker::noop());
    assert!(future.poll(&mut cx).is_pending());
}

async fn success(reply: Response) -> Result<Value> {
    assert_eq!(reply.status(), Status::OK);
    assert_eq!(reply.headers()[HEADER], CURRENT);
    Ok(serde_json::from_slice(
        &to_bytes(reply.into_body(), 65536).await?,
    )?)
}

#[tokio::test]
async fn stopping_after_commit_keeps_the_browser_write_receipt() -> Result<()> {
    let web = fixture().await?;
    let store = &web.0.store;
    let mut db = db::open(&store.path, true, false)?;
    // Queue the real edit behind a write lock. Let SQLite commit it without
    // polling the HTTP handler again until the listener has been withdrawn.
    let lock = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    let mut write = pin!(handle(State(web.clone()), post("/api/writing/day")));
    poll_once(write.as_mut());
    lock.rollback()?;
    timeout(Duration::from_secs(3), store.readout.notified()).await?;
    let words: i64 = db.query_row("SELECT words FROM writing_days", [], |r| r.get(0))?;
    assert_eq!(words, 573);
    web.1.tabs.stop();
    let receipt = success(write.await).await?;
    assert_eq!(receipt["mode"], "saved");
    assert_eq!(receipt["writing"]["days"][0]["words"], 573);
    store.stop().await;
    Ok(())
}

#[tokio::test]
async fn stopping_releases_inflight_tab_wait_and_refuses_new_work() -> Result<()> {
    let web = fixture().await?;
    let mut wait = pin!(handle(State(web.clone()), post("/api/tab/wait")));
    poll_once(wait.as_mut());
    web.1.tabs.stop();
    let reply = timeout(Duration::from_secs(1), wait).await?;
    assert_eq!(success(reply).await?, json!({"stop":true}));
    let late = handle(State(web.clone()), post("/api/writing/day")).await;
    assert_eq!(late.status(), Status::SERVICE_UNAVAILABLE);
    assert_eq!(late.headers()[HEADER], CURRENT);
    web.0.store.stop().await;
    Ok(())
}

#[tokio::test]
async fn stopping_during_body_extraction_prevents_the_write() -> Result<()> {
    // into_body drops the request parts (including extensions) after admission
    // but before the handler can submit the edit to SQLite.
    #[derive(Clone)]
    struct Withdraw(tabs::Tabs);
    impl Drop for Withdraw {
        fn drop(&mut self) {
            self.0.stop();
        }
    }
    let web = fixture().await?;
    let mut request = post("/api/writing/day");
    request
        .extensions_mut()
        .insert(Withdraw(web.1.tabs.clone()));
    let reply = handle(State(web.clone()), request).await;
    assert!(web.1.tabs.stopped());
    assert_eq!(reply.status(), Status::SERVICE_UNAVAILABLE);
    let db = db::open(&web.0.store.path, false, false)?;
    assert!(!db.prepare("SELECT 1 FROM writing_days")?.exists([])?);
    web.0.store.stop().await;
    Ok(())
}

#[tokio::test]
async fn only_one_matching_generation_can_authorize_a_tagged_write() -> Result<()> {
    let web = fixture().await?;
    let health = axum::http::Request::get("/health")
        .header(header::HOST, HOST)
        .body(Body::empty())?;
    let published = success(handle(State(web.clone()), health).await).await?;
    assert_eq!(published["generation"], CURRENT);
    let mut cross_origin = post("/api/writing/day");
    cross_origin.headers_mut().insert(HEADER, CURRENT.parse()?);
    cross_origin.headers_mut().remove(header::ORIGIN);
    assert_eq!(
        handle(State(web.clone()), cross_origin).await.status(),
        Status::FORBIDDEN
    );
    for values in [&["retired"][..], &[""], &[CURRENT, CURRENT]] {
        let mut request = post("/api/writing/day");
        for value in values {
            request.headers_mut().append(HEADER, value.parse()?);
        }
        let response = handle(State(web.clone()), request).await;
        assert_eq!(response.status(), Status::PRECONDITION_FAILED);
        assert_eq!(response.headers()[HEADER], CURRENT);
    }
    let db = db::open(&web.0.store.path, false, false)?;
    assert!(!db.prepare("SELECT 1 FROM writing_days")?.exists([])?);
    let mut request = post("/api/writing/day");
    request.headers_mut().insert(HEADER, CURRENT.parse()?);
    assert_eq!(
        success(handle(State(web.clone()), request).await).await?["mode"],
        "saved"
    );
    web.0.store.stop().await;
    Ok(())
}

#[tokio::test]
async fn browser_isolation_also_covers_render_and_error_responses() -> Result<()> {
    let web = fixture().await?;
    for route in [
        "/",
        "/saved",
        "/health",
        "/api/words/dictionaries",
        "/assets/x.js",
    ] {
        for (key, value) in [
            ("sec-fetch-site", "cross-site"),
            ("sec-fetch-site", "same-site"),
            ("sec-fetch-dest", "iframe"),
        ] {
            let request = axum::http::Request::get(route)
                .header(header::HOST, HOST)
                .header(key, value)
                .body(Body::empty())?;
            let response = handle(State(web.clone()), request).await;
            assert_eq!(response.status(), Status::FORBIDDEN);
            assert_eq!(response.headers()[header::X_FRAME_OPTIONS], "DENY");
            assert_eq!(
                response.headers()[header::CONTENT_SECURITY_POLICY],
                "frame-ancestors 'none'"
            );
        }
    }
    let req = axum::http::Request::get("/health")
        .header(header::HOST, HOST)
        .header("sec-fetch-site", "same-origin")
        .body(Body::empty())?;
    let reply = handle(State(web.clone()), req).await;
    assert_eq!(reply.status(), Status::OK);
    assert_eq!(reply.headers()[header::X_FRAME_OPTIONS], "DENY");
    web.0.store.stop().await;
    Ok(())
}
