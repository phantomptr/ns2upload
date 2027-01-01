//! The page and the calls it makes.
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{middleware, Json, Router};
use futures_util::StreamExt;
use ns2_core::names;
use ns2_core::versions::{all, by_item, changes, Item, Version};
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::app::{App, Busy, Settings};
use crate::update::{newer, VERSION};
use crate::{guard, mcp};

type Shared = State<Arc<App>>;
type Answer = Result<Json<Value>, Refused>;

pub struct Refused(StatusCode, pub String);
impl IntoResponse for Refused {
    fn into_response(self) -> Response {
        (self.0, Json(json!({ "error": self.1 }))).into_response()
    }
}
impl<E: std::fmt::Display> From<E> for Refused {
    fn from(e: E) -> Self {
        Refused(StatusCode::BAD_REQUEST, e.to_string())
    }
}
fn started(r: Result<u64, Busy>) -> Answer {
    match r {
        Ok(id) => Ok(Json(json!({ "job": id }))),
        Err(Busy) => Err(Refused(StatusCode::CONFLICT, "Something else is running. Wait for it, or stop it".into())),
    }
}

pub fn router(app: Arc<App>) -> Router {
    let file = |kind: &'static str, body: &'static str| get(move || async move { ([(header::CONTENT_TYPE, kind)], body) });
    Router::new()
        .route("/", file("text/html; charset=utf-8", include_str!("page/index.html")))
        .route("/page.css", file("text/css; charset=utf-8", include_str!("page/page.css")))
        .route("/page.js", file("text/javascript; charset=utf-8", include_str!("page/page.js")))
        .route("/icon.svg", file("image/svg+xml", include_str!("page/icon.svg")))
        .route("/thanks", get(|| async { Redirect::permanent("/thanks/") })) // its files are beside it
        .route("/thanks/", file("text/html; charset=utf-8", include_str!("page/thanks/index.html")))
        .route("/thanks/thanks.css", file("text/css; charset=utf-8", include_str!("page/thanks/thanks.css")))
        .route("/thanks/thanksSky.css", file("text/css; charset=utf-8", include_str!("page/thanks/thanksSky.css")))
        .route("/thanks/thanks.js", file("text/javascript; charset=utf-8", include_str!("page/thanks/thanks.js")))
        .route("/thanks/starHeart.js", file("text/javascript; charset=utf-8", include_str!("page/thanks/starHeart.js")))
        .route("/thanks/supporters.json", file("application/json", include_str!("page/thanks/supporters.json")))
        .route("/phone.svg", get(phone))
        .route("/cover/{title}", get(cover))
        .route("/api/state", get(state))
        .route("/api/settings", post(settings))
        .route("/api/find", post(find_consoles))
        .route("/api/code", post(code))
        .route("/api/backup", post(|State(a): Shared| async move { started(a.backup(false)) }))
        .route("/api/stop", post(|State(a): Shared| async move { a.stop()?; Answer::Ok(Json(json!({}))) }))
        .route("/api/versions", get(versions))
        .route("/api/version", get(version))
        .route("/api/files", get(files))
        .route("/api/restore", post(restore))
        .route("/api/incoming", post(|State(a): Shared| async move { Answer::Ok(Json(json!({ "lot": a.new_lot()? }))) }))
        .route("/api/incoming/file", post(incoming).layer(axum::extract::DefaultBodyLimit::disable()))
        .route("/api/incoming/drop", post(|State(a): Shared, Json(l): Json<Lot>| async move { a.drop_lot(l.lot); Answer::Ok(Json(json!({}))) }))
        .route("/api/send", post(|State(a): Shared, Json(l): Json<Lot>| async move { started(a.send_lot(l.lot, l.to)?) }))
        .route("/api/card", get(card))
        .route("/api/get", post(|State(a): Shared, Json(p): Json<OnCard>| async move { started(a.get(p.path)?) }))
        .route("/api/ready", get(ready))
        .route("/api/leave-out", post(leave_out))
        .route("/api/autostart", post(|State(a): Shared, Json(s): Json<Switch>| async move { a.start_with_computer(s.on)?; Answer::Ok(Json(json!({}))) }))
        .route("/api/update/look", post(|State(a): Shared| async move { a.look_for_update().await?; Answer::Ok(Json(json!({}))) }))
        .route("/api/update", post(|State(a): Shared| async move { a.update()?; Answer::Ok(Json(json!({}))) }))
        .route("/api/update/console", post(|State(a): Shared| async move { started(a.update_console()) }))
        .route("/api/quit", post(|State(a): Shared| async move { a.end()?; Answer::Ok(Json(json!({}))) }))
        .route("/mcp", post(mcp::answer))
        .layer(middleware::from_fn_with_state(app.clone(), guard::guard))
        .with_state(app)
}

async fn state(State(a): Shared) -> Json<Value> {
    let (settings, console, job) = (a.settings.lock().unwrap().clone(), a.console.lock().unwrap().clone(), a.job.lock().unwrap().clone());
    // None: this system cannot start it with the computer.
    let autostart = a.autostart.get().map(|s| s.is_on());
    let update = a.news.lock().unwrap().clone();
    // The two belong together: a console that is behind is offered this version.
    let behind = matches!(&console, crate::app::Console::Here { helper, .. } if newer(VERSION, helper));
    Json(json!({ "engine": VERSION, "update": update, "console_behind": behind, "settings": settings, "console": console, "job": job, "phone": a.phone.get(), "autostart": autostart }))
}

async fn phone(State(a): Shared) -> Response {
    let Some(code) = a.phone.get().and_then(|l| qrcode::QrCode::new(l).ok()) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let svg = code.render::<qrcode::render::svg::Color>().min_dimensions(220, 220).build();
    ([(header::CONTENT_TYPE, "image/svg+xml")], svg).into_response()
}

async fn settings(State(a): Shared, Json(s): Json<Settings>) -> Answer {
    a.set(s)?;
    Ok(Json(json!({})))
}
/// Consoles in the home network, for a person to choose from.
async fn find_consoles(State(a): Shared) -> Answer {
    Ok(Json(json!(a.find().await?)))
}
#[derive(Deserialize)]
struct Code {
    code: String,
}
async fn code(State(a): Shared, Json(c): Json<Code>) -> Answer {
    a.enter_code(&c.code).await?;
    Ok(Json(json!({})))
}

/// Reading some thousand file names a version takes a moment: not on the threads that answer.
async fn load(a: &App) -> Result<Vec<Version>, Refused> {
    let root = a.root()?;
    if !root.is_dir() {
        return Ok(vec![]);
    }
    Ok(tokio::task::spawn_blocking(move || all(&root)).await??)
}

pub fn summary(old: Option<&Version>, v: &Version) -> Value {
    json!({
        "name": v.name,
        "made": v.made,
        "firmware": v.firmware,
        "kaihen": v.kaihen,
        "updated": old.map(|o| v.updated(o)).unwrap_or_default(),
        "saves": v.items.iter().filter(|i| i.id.starts_with("save:")).count(),
        "bytes": v.items.iter().map(Item::bytes).sum::<u64>(),
        // Everything is new in the first one: that says nothing.
        "changes": old.map(|o| by_item(&changes(Some(o), v))).unwrap_or_default(),
        "first": old.is_none(),
    })
}
pub async fn summaries(a: &App) -> Result<Vec<Value>, Refused> {
    let all = load(a).await?;
    Ok((0..all.len()).rev().map(|i| summary(i.checked_sub(1).map(|p| &all[p]), &all[i])).collect())
}
async fn versions(State(a): Shared) -> Answer {
    Ok(Json(json!(summaries(&a).await?)))
}

#[derive(Deserialize)]
struct Which {
    name: String,
    #[serde(default)]
    path: String,
}
async fn find(a: &App, name: &str) -> Result<Version, Refused> {
    let found = load(a).await?.into_iter().find(|v| v.name == name);
    found.ok_or_else(|| Refused(StatusCode::NOT_FOUND, "That backup is not in the folder any more".into()))
}
/// A game's picture, which a backup brought along (`ns2_core::told`).
async fn cover(State(a): Shared, axum::extract::Path(title): axum::extract::Path<String>) -> Response {
    let file = a.root().ok().and_then(|r| ns2_core::told::cover(&r, &title));
    match file.and_then(|f| std::fs::read(f).ok()) {
        Some(b) => ([(header::CONTENT_TYPE, "image/jpeg"), (header::CACHE_CONTROL, "private, max-age=86400")], b).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}
async fn version(State(a): Shared, Query(w): Query<Which>) -> Answer {
    let v = find(&a, &w.name).await?;
    let item = |i: &Item| {
        json!({
            "name": i.name, "folder": i.folder, "bytes": i.bytes(),
            "files": i.files.iter().filter(|f| f.hash.is_some()).count(),
            "single": i.files.len() == 1 && i.files[0].path.is_empty(),
            "saved_at": i.saved_at, "old_because": i.old_because, "too_deep": i.too_deep,
            "left_out": { "files": i.left_out.len(), "bytes": i.left_out.iter().map(|f| f.size).sum::<u64>() },
        })
    };
    let of = |kind: &str| v.items.iter().filter(|i| i.id.starts_with(kind)).map(item).collect::<Vec<_>>();
    Ok(Json(json!({ "name": v.name, "made": v.made, "saves": of("save:"), "setup": of("setup:"), "without": v.without, "missing": v.missing })))
}

/// What is directly in a folder of a version: `path` is like setup/switch.
async fn files(State(a): Shared, Query(w): Query<Which>) -> Answer {
    let v = find(&a, &w.name).await?;
    let mut out: BTreeMap<String, (bool, u64, u64)> = BTreeMap::new();
    for i in &v.items {
        let Some(inside) = w.path.strip_prefix(&i.folder).filter(|r| r.is_empty() || r.starts_with('/')) else { continue };
        let inside = inside.trim_matches('/');
        for f in &i.files {
            let rest = if inside.is_empty() { Some(f.path.as_str()) } else { f.path.strip_prefix(inside).and_then(|r| r.strip_prefix('/')) };
            let Some(rest) = rest.filter(|r| !r.is_empty()) else { continue };
            let (name, deeper) = rest.split_once('/').map_or((rest, false), |(n, _)| (n, true));
            let e = out.entry(name.into()).or_default();
            e.0 |= deeper || f.hash.is_none();
            e.1 += u64::from(f.hash.is_some());
            e.2 += f.size;
        }
    }
    let list = out.into_iter().map(|(name, (folder, files, bytes))| json!({ "name": name, "folder": folder, "files": files, "bytes": bytes }));
    Ok(Json(json!(list.collect::<Vec<_>>())))
}

#[derive(Deserialize)]
struct Restore {
    version: String,
    what: String,
}
async fn restore(State(a): Shared, Json(r): Json<Restore>) -> Answer {
    started(a.restore(&r.version, &r.what)?)
}

#[derive(Deserialize)]
struct Lot {
    lot: u64,
    #[serde(default)]
    to: String,
}
#[derive(Deserialize)]
struct Switch {
    on: bool,
}
#[derive(Deserialize)]
struct OnCard {
    path: String,
}

#[derive(Deserialize)]
struct Arriving {
    lot: u64,
    /// With the folders it is in: "app/lib/x".
    path: String,
}
/// A file from the browser: kept here until all of its lot are whole, then sent to the console.
async fn incoming(State(a): Shared, Query(q): Query<Arriving>, body: axum::body::Body) -> Answer {
    let bad = |why: String| Refused(StatusCode::BAD_REQUEST, why);
    if q.path.split('/').any(|p| matches!(p, "" | "." | "..")) {
        return Err(bad("The console cannot have a file of that name".into()));
    }
    if let Some(why) = names::refused(&q.path).or_else(|| names::unstorable(&q.path, cfg!(windows))) {
        return Err(bad(why));
    }
    let lot = a.lot(q.lot).ok_or_else(|| bad("It took too long: send the files again".into()))?;
    let path = lot.0.join(&q.path);
    tokio::fs::create_dir_all(path.parent().unwrap_or(&lot.0)).await?;
    let mut f = tokio::fs::File::create_new(&path).await.map_err(|e| bad(format!("{}: {e}", q.path)))?;
    let mut parts = body.into_data_stream();
    while let Some(part) = parts.next().await {
        let part = part.map_err(|e| bad(format!("The file did not arrive whole: {e}")))?;
        f.write_all(&part).await?;
    }
    f.flush().await?;
    Ok(Json(json!({})))
}

/// What is in a folder of the card.
async fn card(State(a): Shared, Query(p): Query<OnCard>) -> Answer {
    let found = a.look_at(&p.path).await?;
    let top = p.path.trim_matches('/').is_empty();
    let without = if top { tokio::task::spawn_blocking(move || a.without()).await?? } else { vec![] };
    let list = found.iter().map(|f| {
        let mut one = json!({ "name": f.name, "folder": f.folder });
        if let Some((files, bytes)) = f.inside {
            (one["files"], one["bytes"]) = (json!(files), json!(bytes));
        }
        if top {
            one["left_out"] = json!(without.iter().any(|n| n.eq_ignore_ascii_case(&f.name)));
        }
        one
    });
    Ok(Json(json!(list.collect::<Vec<_>>())))
}

#[derive(Deserialize)]
struct LeaveOut {
    name: String,
    out: bool,
}
async fn leave_out(State(a): Shared, Json(l): Json<LeaveOut>) -> Answer {
    tokio::task::spawn_blocking(move || a.leave_out(&l.name, l.out)).await??;
    Ok(Json(json!({})))
}

#[derive(Deserialize)]
struct Ready {
    job: u64,
}
/// The file that `/api/get` made, once. It is removed when it has gone out, or when the browser gave up.
async fn ready(State(a): Shared, Query(r): Query<Ready>) -> Result<Response, Refused> {
    let gone = || Refused(StatusCode::NOT_FOUND, "That file is not here any more: download it again".into());
    let (dir, path): (_, PathBuf) = a.take_ready(r.job).ok_or_else(gone)?;
    let f = tokio::fs::File::open(&path).await?;
    let size = f.metadata().await?.len();
    let name: String = path.file_name().unwrap_or_default().as_encoded_bytes().iter().map(|b| format!("%{b:02X}")).collect();
    let parts = futures_util::stream::try_unfold((f, dir), |(mut f, dir)| async move {
        let mut b = Vec::with_capacity(256 << 10);
        let n = f.read_buf(&mut b).await?;
        Ok::<_, std::io::Error>((n > 0).then_some((b, (f, dir))))
    });
    let headers = [
        (header::CONTENT_TYPE, "application/octet-stream".to_string()),
        (header::CONTENT_LENGTH, size.to_string()),
        (header::CONTENT_DISPOSITION, format!("attachment; filename*=UTF-8''{name}")),
    ];
    Ok((headers, axum::body::Body::from_stream(parts)).into_response())
}
