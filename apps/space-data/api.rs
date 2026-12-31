use super::*;
use axum::{
    extract::{Request, State},
    http::{header, HeaderMap, Method, StatusCode as Status},
    response::{IntoResponse, Response},
    Json, Router,
};
use space_protocol::WEB_GENERATION_HEADER as GENERATION;
use space_transport as ipc;
use std::sync::Arc;
use tokio::time::{timeout, Duration};
#[cfg(test)]
mod tests;

#[derive(Clone)]
pub struct App {
    pub store: db::Store,
    pub profile: PathBuf,
    pub web: PathBuf,
    pub jobs: jobs::Jobs,
    pub monitor: monitor::Control,
    pub sound: space_sound::Control,
    pub panel: devices::view::PanelCache,
    pub render: Arc<tokio::sync::Mutex<()>>,
    pub filters: words::filters::Filters,
}
type Web = (Arc<App>, Arc<web_listener::Origin>);
pub fn router(app: Arc<App>, origin: Arc<web_listener::Origin>) -> Router {
    Router::new().fallback(handle).with_state((app, origin))
}
fn single<'a>(headers: &'a HeaderMap, key: &str) -> Option<&'a str> {
    let mut values = headers.get_all(key).iter();
    let value = values.next()?.to_str().ok()?;
    values.next().is_none().then_some(value)
}
fn allowed(req: &Request, host: &str) -> bool {
    let h = req.headers();
    if single(h, "host") != Some(host) {
        return false;
    }
    if h.contains_key("origin") || req.method() != Method::GET {
        if single(h, "origin") != Some(format!("http://{host}").as_str()) {
            return false;
        }
    }
    // Same-site includes unrelated ports on loopback. Require the exact origin
    // for browser fetches, while accepting direct navigation and native clients.
    (!h.contains_key("sec-fetch-site")
        || matches!(single(h, "sec-fetch-site"), Some("none" | "same-origin")))
        && !h
            .get_all("sec-fetch-dest")
            .iter()
            .any(|v| v == "frame" || v == "iframe" || v == "object" || v == "embed")
}
fn protected(mut out: Response) -> Response {
    let h = out.headers_mut();
    h.insert(header::X_FRAME_OPTIONS, "DENY".parse().unwrap());
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        "frame-ancestors 'none'".parse().unwrap(),
    );
    h.insert(
        "cross-origin-resource-policy",
        "same-origin".parse().unwrap(),
    );
    h.entry(header::CACHE_CONTROL)
        .or_insert("no-store".parse().unwrap());
    h.insert(header::X_CONTENT_TYPE_OPTIONS, "nosniff".parse().unwrap());
    h.insert(header::REFERRER_POLICY, "no-referrer".parse().unwrap());
    out
}
async fn handle(State((app, origin)): State<Web>, req: Request) -> Response {
    if !allowed(&req, &origin.authority) {
        return protected(Status::FORBIDDEN.into_response());
    }
    let Ok(generation) = origin.generation.parse() else {
        return protected(Status::INTERNAL_SERVER_ERROR.into_response());
    };
    let mut out = if origin.tabs.stopped() {
        Status::SERVICE_UNAVAILABLE.into_response()
    } else if req.headers().contains_key(GENERATION)
        && single(req.headers(), GENERATION) != Some(origin.generation.as_str())
    {
        // Native callers pin a publication. Browser tabs can reconnect on
        // the same origin without a custom header.
        Status::PRECONDITION_FAILED.into_response()
    } else {
        // Check stop again after reading a body, before starting work. Once
        // dispatched, preserve the commit receipt or the tab's stop signal.
        dispatch(app, &origin, req).await.unwrap_or_else(|_| {
            (
                Status::INTERNAL_SERVER_ERROR,
                Json(json!({"error":"读取或保存失败，请检查本机资料目录。"})),
            )
                .into_response()
        })
    };
    let h = out.headers_mut();
    h.insert(GENERATION, generation);
    protected(out)
}
fn html(content: Vec<u8>) -> Response {
    (
        [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
        content,
    )
        .into_response()
}
async fn asset(web: &Path, name: &str) -> Result<Response> {
    let parts: Vec<_> = name.split('/').collect();
    if !parts.iter().all(|s| {
        !s.is_empty()
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
            && paths::name_ok(s)
    }) {
        return Ok(Status::NOT_FOUND.into_response());
    }
    let mime = match name.rsplit('.').next() {
        Some("css") => "text/css; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        Some("webp") => "image/webp",
        Some("md" | "txt") => "text/plain; charset=utf-8",
        _ => return Ok(Status::NOT_FOUND.into_response()),
    };
    let path = paths::at(web, &parts)?;
    if !path.is_file() {
        return Ok(Status::NOT_FOUND.into_response());
    }
    Ok((
        [
            (header::CONTENT_TYPE, mime),
            (header::CACHE_CONTROL, "private, no-cache"),
        ],
        tokio::fs::read(path).await?,
    )
        .into_response())
}
fn with_keyboard(mut snapshot: Value, profile: &std::path::Path, online: bool) -> Result<Value> {
    // The optional layout belongs only to the local view. Do not attach it
    // to another member's snapshot, a mixed view or its offline renderer.
    let devices = &snapshot["devices"];
    let scope = devices["scope"].as_str().unwrap_or_default();
    if (scope.is_empty() && devices["otherThrough"].is_string())
        || (!scope.is_empty() && devices["local"].as_str() != Some(scope))
    {
        return Ok(snapshot);
    }
    if let Ok(Some(board)) = space_storage::keyboard::load(&profile.join("Config/SpaceKeys")) {
        if online {
            if let Some(allocation) = &board.allocation {
                snapshot["keyboardAllocation"] = serde_json::to_value(allocation)?;
            }
        }
        snapshot["keyboardProfile"] = serde_json::to_value(board)?;
    }
    Ok(snapshot)
}

async fn saved(app: &App, scope: String) -> Result<Response> {
    let _gate = app.render.lock().await;
    let profile = app.profile.clone();
    let bytes = app
        .store
        .read(move |c| {
            Ok(serde_json::to_vec(&with_keyboard(
                devices::snapshot(c, &scope, false, false, false, 0, 0)?,
                &profile,
                false,
            )?)?)
        })
        .await?;
    use std::process::Stdio;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut child = tokio::process::Command::new(app.web.join("Render/qjs.exe"))
        .current_dir(&app.web)
        .arg("Render/home.mjs")
        .arg(db::today())
        .creation_flags(0x08000000)
        .kill_on_drop(true)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut input = child.stdin.take().context("渲染输入不可用")?;
    let mut output = child
        .stdout
        .take()
        .context("渲染输出不可用")?
        .take(32 * 1024 * 1024 + 1);
    let mut page = Vec::new();
    let render = async {
        let send = async move {
            input.write_all(&bytes).await?;
            drop(input);
            std::io::Result::Ok(())
        };
        let (_, size) = tokio::try_join!(send, output.read_to_end(&mut page))?;
        ensure!(
            (1..=32 * 1024 * 1024).contains(&size) && child.wait().await?.success(),
            "渲染失败"
        );
        Ok::<_, anyhow::Error>(())
    };
    if !matches!(timeout(Duration::from_secs(8), render).await, Ok(Ok(()))) {
        let _ = child.kill().await;
        return Ok(Status::SERVICE_UNAVAILABLE.into_response());
    }
    Ok(html(page))
}
fn invalid() -> Response {
    (
        Status::BAD_REQUEST,
        Json(json!({"ok":false,"error":"请核对日期、字数、时长和周报内容。"})),
    )
        .into_response()
}
async fn edit(store: &db::Store, origin: &web_listener::Origin, req: Request) -> Result<Response> {
    if !single(req.headers(), "content-type").is_some_and(|s| {
        s.split(';')
            .next()
            .unwrap_or("")
            .trim()
            .eq_ignore_ascii_case("application/json")
    }) {
        return Ok(invalid());
    }
    let Ok(bytes) = axum::body::to_bytes(req.into_body(), 8192).await else {
        return Ok(Status::PAYLOAD_TOO_LARGE.into_response());
    };
    if origin.tabs.stopped() {
        return Ok(Status::SERVICE_UNAVAILABLE.into_response());
    }
    let Ok(change) = writing::parse(&bytes) else {
        return Ok(invalid());
    };
    let field = if change.week { "start" } else { "date" };
    let key = change.key.clone();
    match store
        .write_activity(move |c| writing::save(c, change))
        .await
    {
        Ok(writing::Saved::Conflict(prior)) => Ok((
            Status::CONFLICT,
            Json(json!({"ok":false,"error":"该记录已更新，请核对后再保存。","current":prior})),
        )
            .into_response()),
        Ok(writing::Saved::Success(mode)) => {
            let mut result = json!({"ok":true,"mode":mode});
            result[field] = json!(key);
            result["writing"] = store.read(|c| devices::writing(c, "")).await?;
            Ok(Json(result).into_response())
        }
        Err(e) => {
            use rusqlite::ErrorCode::*;
            match e
                .downcast_ref::<rusqlite::Error>()
                .and_then(|x| x.sqlite_error_code())
            {
                Some(ConstraintViolation) => Ok(invalid()),
                Some(DatabaseBusy | DatabaseLocked) => Ok((
                    Status::SERVICE_UNAVAILABLE,
                    Json(json!({"ok":false,"error":"统计库正在保存其他数据，请稍后重试。"})),
                )
                    .into_response()),
                _ => Err(e),
            }
        }
    }
}
async fn dispatch(app: Arc<App>, origin: &web_listener::Origin, req: Request) -> Result<Response> {
    let store = &app.store;
    let jobs = &app.jobs;
    let profile = &app.profile;
    let path = req.uri().path();
    let args = form_urlencoded::parse(req.uri().query().unwrap_or("").as_bytes())
        .into_owned()
        .collect::<Vec<_>>();
    let arg = |name: &str| {
        args.iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
            .unwrap_or("")
    };
    let num = |key: &str| arg(key).parse::<i64>().unwrap_or_default();
    let scope = arg("device").to_owned();
    if !scope.is_empty() && (scope.len() != 32 || !scope.bytes().all(|b| b.is_ascii_hexdigit())) {
        return Ok(Status::BAD_REQUEST.into_response());
    }
    let wait_words = arg("wait") == "1";
    let method = req.method();
    if method == Method::POST {
        if path == "/api/activity/sound" {
            if !scope.is_empty() {
                let id = scope.clone();
                if !store
                    .read(move |c| devices::includes_monitor(c, &id))
                    .await?
                {
                    return Ok(invalid());
                }
            }
            let Ok(body) = axum::body::to_bytes(req.into_body(), 16384).await else {
                return Ok(Status::BAD_REQUEST.into_response());
            };
            if origin.tabs.stopped() {
                return Ok(Status::SERVICE_UNAVAILABLE.into_response());
            }
            let Some(cfg) = space_sound::Settings::parse(&body) else {
                return Ok(Status::BAD_REQUEST.into_response());
            };
            return Ok(Json(app.sound.configure(store, cfg).await?).into_response());
        }
        if path == "/api/words/dictionaries" {
            if !single(req.headers(), "content-type").is_some_and(|s| {
                s.split(';')
                    .next()
                    .is_some_and(|v| v.trim().eq_ignore_ascii_case("application/json"))
            }) {
                return Ok(Status::BAD_REQUEST.into_response());
            }
            let Ok(body) = axum::body::to_bytes(req.into_body(), 20480).await else {
                return Ok(Status::BAD_REQUEST.into_response());
            };
            if origin.tabs.stopped() {
                return Ok(Status::SERVICE_UNAVAILABLE.into_response());
            }
            let (p, filters) = (profile.clone(), app.filters.clone());
            let result = tokio::task::spawn_blocking(move || filters.save(&p, &body)).await?;
            return Ok(if result.is_ok() {
                Json(json!({"ok":true})).into_response()
            } else {
                Status::BAD_REQUEST.into_response()
            });
        }
        if path == "/api/writing/day" {
            if !scope.is_empty() {
                return Ok((
                    Status::CONFLICT,
                    Json(json!({"error":"请切换至全部设备后再编辑写作记录"})),
                )
                    .into_response());
            }
            return edit(store, origin, req).await;
        }
        let path = path.to_owned();
        if axum::body::to_bytes(req.into_body(), 8192).await.is_err() {
            return Ok(Status::PAYLOAD_TOO_LARGE.into_response());
        }
        if origin.tabs.stopped() {
            return Ok(Status::SERVICE_UNAVAILABLE.into_response());
        }
        let result = match path.as_str() {
            "/api/tab/wait" => origin.tabs.wait().await?,
            "/api/tab/ready" => origin.tabs.ready(arg("probe"), arg("tab")).await,
            "/api/tab/find" => origin.tabs.find(arg("opening") == "1").await?,
            "/api/tab/finish" => origin.tabs.finish(arg("tab"), arg("section")),
            // Startup verification needs an explicit durable receipt. No
            // activity rows, collection jobs or unverified pipe clients.
            "/api/activity/checkpoint" if scope.is_empty() => {
                json!({"confirmed":matches!(ipc::flush(profile).await, Ok(ipc::Ack::Confirmed))})
            }
            "/api/activity/panel" if scope.is_empty() => {
                // The panel requests its own checkpoint. Only independent web
                // refreshes below need to call back into the host.
                jobs.wind
                    .start(wind::collect(store.clone(), profile.clone()));
                let stale = timeout(Duration::from_millis(1800), jobs.wind.wait())
                    .await
                    .is_err()
                    || jobs.wind.failed();
                let panel = app.panel.clone();
                store.read(move |c| panel.read(c, stale)).await?
            }
            "/api/activity/refresh" => {
                jobs.wind
                    .start(wind::collect(store.clone(), profile.clone()));
                let _ = ipc::flush(profile).await;
                let (sv, wv) = (num("space"), num("writing"));
                let p = profile.clone();
                store
                    .read(move |c| {
                        with_keyboard(
                            devices::snapshot(c, &scope, true, true, false, sv, wv)?,
                            &p,
                            true,
                        )
                    })
                    .await?
            }
            "/api/activity/icons" => {
                jobs.icons
                    .start(icons::sync(store.clone(), profile.clone()));
                jobs.icons.wait().await;
                let p = profile.clone();
                let mut v = store
                    .read(move |c| {
                        with_keyboard(
                            devices::snapshot(c, &scope, true, true, false, 0, 0)?,
                            &p,
                            true,
                        )
                    })
                    .await?;
                v["collectionError"] = json!(jobs.warning());
                v
            }
            "/api/words/refresh" => {
                let p = profile.clone();
                let filters = app.filters.clone();
                jobs.words.start(async move {
                    tokio::task::spawn_blocking(move || {
                        let result = words::sync(&p);
                        filters.invalidate();
                        result
                    })
                    .await?
                });
                if wait_words {
                    let _ =
                        tokio::time::timeout(Duration::from_millis(250), jobs.words.wait()).await;
                }
                return Ok((
                    Status::ACCEPTED,
                    Json(json!({"collecting":jobs.words.busy()})),
                )
                    .into_response());
            }
            _ => return Ok(Status::NOT_FOUND.into_response()),
        };
        return Ok(Json(result).into_response());
    }
    if method != Method::GET {
        return Ok(Status::METHOD_NOT_ALLOWED.into_response());
    }
    let v = match path {
        "/" => {
            return Ok(match tokio::fs::read(app.web.join("index.html")).await {
                Ok(body) => html(body),
                Err(_) => (
                    Status::SERVICE_UNAVAILABLE,
                    "迹录页面暂不可用。后台仍可记录，请检查 Modules/Jilu。",
                )
                    .into_response(),
            })
        }
        "/index.html" => return Ok(axum::response::Redirect::temporary("/").into_response()),
        "/favicon.ico" => return Ok(Status::NO_CONTENT.into_response()),
        "/saved" => return saved(&app, scope).await,
        s if s.starts_with("/assets/") => return asset(&app.web, &s[1..]).await,
        "/health" => {
            json!({"pid":std::process::id(),"generation":origin.generation,"profile":space_protocol::id(profile),"sqlite":rusqlite::version(),"engine":"rust","version":env!("CARGO_PKG_VERSION"),"edition":space_core::EDITION,"deviceFormat":devices::FORMAT})
        }
        "/api/activity/clipboard" => {
            let (start, end) = (arg("start").to_owned(), arg("end").to_owned());
            if !db::is_day(&start) || !db::is_day(&end) || start > end {
                return Ok(Status::BAD_REQUEST.into_response());
            }
            store
                .read(move |c| devices::view::clipboard(c, &scope, &start, &end))
                .await?
        }
        "/api/activity/inventory" => {
            let root = profile.clone();
            let id = arg("section").to_string();
            let export = arg("export") == "1";
            store
                .read(move |c| {
                    if id.is_empty() {
                        inventory::report(c, &root, &scope)
                    } else {
                        inventory::records(c, &scope, &id, export)
                    }
                })
                .await?
        }
        "/api/activity/sound" => {
            let day = arg("day").to_owned();
            if !day.is_empty() && !db::is_day(&day) {
                return Ok(Status::BAD_REQUEST.into_response());
            }
            let sound = app.sound.clone();
            let full = arg("archive") == "1";
            store
                .read(move |c| sound.report(c, &scope, &day, full))
                .await?
        }
        "/api/activity/monitor/apps" => {
            let (start, end) = (arg("start").to_owned(), arg("end").to_owned());
            let months = match arg("bucket") {
                "" => false,
                "month" if start != end => true,
                _ => return Ok(Status::BAD_REQUEST.into_response()),
            };
            let parse = |s: &str| chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").ok();
            if !db::is_day(&start)
                || !db::is_day(&end)
                || !parse(&start)
                    .zip(parse(&end))
                    .is_some_and(|(a, b)| (0..=365).contains(&(b - a).num_days()))
            {
                return Ok(Status::BAD_REQUEST.into_response());
            }
            store
                .read(move |c| monitor::apps(c, &scope, &start, &end, months))
                .await?
        }
        "/api/activity/monitor/compare" => {
            store.read(move |c| monitor::comparison(c, &scope)).await?
        }
        "/api/activity/monitor" => {
            let day = arg("day").to_owned();
            let since = num("since");
            if (!day.is_empty() && !db::is_day(&day)) || since < 0 {
                return Ok(Status::BAD_REQUEST.into_response());
            }
            let status = app.monitor.status();
            store
                .read(move |c| monitor::snapshot(c, &scope, &day, since, status))
                .await?
        }
        "/api/activity/devices" => {
            let data = paths::at(profile, &["Data", "SpaceData"])?;
            store.read(move |c| devices::provenance(c, &data)).await?
        }
        "/api/activity" => {
            let icons = arg("icons") != "0";
            let p = profile.clone();
            store
                .read(move |c| {
                    with_keyboard(
                        devices::snapshot(c, &scope, false, true, icons, 0, 0)?,
                        &p,
                        true,
                    )
                })
                .await?
        }
        "/api/stats" => {
            store
                .read(move |c| devices::view::space(c, &scope, 0))
                .await?
        }
        "/api/icons" => store.read(queries::icons).await?,
        "/api/activity/status" => {
            json!({"collecting":jobs.wind.busy()||jobs.icons.busy(),"collectionError":jobs.warning()})
        }
        "/api/words/dictionaries" => {
            let (p, filters) = (profile.clone(), app.filters.clone());
            tokio::task::spawn_blocking(move || filters.choices(&p)).await??
        }
        "/api/words/status" => {
            if wait_words {
                let _ = tokio::time::timeout(Duration::from_secs(5), jobs.words.wait()).await;
            }
            json!({"collecting":jobs.words.busy(),"failed":jobs.words.failed()})
        }
        _ => match path.split('/').collect::<Vec<_>>().as_slice() {
            ["", "api", "activity", "source", src @ ("keystats" | "windinput")] => {
                let name = src.to_string();
                if name == "windinput" {
                    jobs.wind.wait().await;
                }
                let (detail, since) = (arg("detail") == "1", num("since"));
                store
                    .read(move |c| devices::source(c, &scope, &name, detail, since))
                    .await?
            }
            ["", "api", "activity", "keyboard", kind, start, end] => {
                let apps = args
                    .iter()
                    .filter(|(k, _)| k == "app")
                    .map(|(_, v)| v.clone())
                    .collect::<Vec<_>>();
                if !db::is_day(start)
                    || !db::is_day(end)
                    || start > end
                    || !matches!(*kind, "detail" | "app")
                    || (*kind == "app" && apps.is_empty())
                    || (*kind == "detail" && args.iter().any(|(k, _)| k != "device"))
                    || apps.len() > 128
                    || apps.iter().any(|s| s.trim().is_empty())
                {
                    return Ok(Status::BAD_REQUEST.into_response());
                }
                let (start, end) = (start.to_string(), end.to_string());
                store
                    .read(move |c| devices::keyboard(c, &scope, &start, &end, apps))
                    .await?
            }
            ["", "api", "words", d, tail @ ..] => {
                let period = match tail {
                    [] => "day",
                    [p @ ("7" | "30" | "all")] => *p,
                    _ => return Ok(Status::BAD_REQUEST.into_response()),
                };
                if !db::is_day(d) {
                    return Ok(Status::BAD_REQUEST.into_response());
                }
                let (p, d, range) = (profile.clone(), d.to_string(), period.to_owned());
                let state = jobs.words.state();
                let collecting = state == jobs::State::Busy;
                let failed = matches!(state, jobs::State::Failed | jobs::State::SegmentationFailed);
                let filters = app.filters.clone();
                let mut words = store
                    .read(move |c| {
                        let mut data =
                            devices::terms(c, &p, &scope, &d, &range, collecting, failed)?;
                        filters.apply(&p, &mut data)?;
                        Ok(data)
                    })
                    .await?;
                if state == jobs::State::SegmentationFailed {
                    words["segmentationFailed"] = json!(true);
                }
                words
            }
            _ => return Ok(Status::NOT_FOUND.into_response()),
        },
    };
    Ok(Json(v).into_response())
}
