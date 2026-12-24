//! The page and the calls it makes.
use std::collections::BTreeMap;
use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{middleware, Json, Router};
use futures_util::StreamExt;
use ns2_core::versions::{all, by_item, changes, Item, Version};
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::io::AsyncWriteExt;

use crate::app::{App, Busy, Settings};
use crate::{guard, mcp};

type Shared = State<Arc<App>>;
type Answer = Result<Json<Value>, Refused>;

pub struct Refused(StatusCode, String);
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
        .route("/phone.svg", get(phone))
        .route("/api/state", get(state))
        .route("/api/settings", post(settings))
        .route("/api/pair", post(pair))
        .route("/api/code", post(code))
        .route("/api/backup", post(|State(a): Shared| async move { started(a.backup(None)) }))
        .route("/api/stop", post(|State(a): Shared| async move { a.stop()?; Answer::Ok(Json(json!({}))) }))
        .route("/api/versions", get(versions))
        .route("/api/version", get(version))
        .route("/api/files", get(files))
        .route("/api/restore", post(restore))
        .route("/api/send", post(send).layer(axum::extract::DefaultBodyLimit::disable()))
        .route("/mcp", post(mcp::answer))
        .layer(middleware::from_fn_with_state(app.clone(), guard::guard))
        .with_state(app)
}

async fn state(State(a): Shared) -> Json<Value> {
    let (settings, console, job) = (a.settings.lock().unwrap().clone(), a.console.lock().unwrap().clone(), a.job.lock().unwrap().clone());
    Json(json!({ "engine": env!("CARGO_PKG_VERSION"), "settings": settings, "console": console, "job": job, "phone": a.phone.get() }))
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
async fn pair(State(a): Shared) -> Answer {
    Ok(Json(json!({ "paired": a.pair().await? })))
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
    let root = a.root();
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
    Ok(Json(json!({ "name": v.name, "made": v.made, "saves": of("save:"), "setup": of("setup:"), "without": v.without })))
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
struct Send {
    to: String,
    name: String,
}
/// A file from the browser: kept here until it is whole, then sent to the console.
async fn send(State(a): Shared, Query(q): Query<Send>, body: axum::body::Body) -> Answer {
    if q.name.is_empty() || q.name.starts_with('.') || q.name.contains(['/', '\\', ':']) {
        return Err(Refused(StatusCode::BAD_REQUEST, "The console cannot have a file of that name".into()));
    }
    if a.job.lock().unwrap().running {
        return started(Err(Busy));
    }
    let dir = a.incoming();
    tokio::fs::create_dir_all(&dir).await?;
    let path = dir.join(&q.name);
    let mut f = tokio::fs::File::create(&path).await?;
    let mut parts = body.into_data_stream();
    while let Some(part) = parts.next().await {
        let wrote = match part {
            Ok(p) => f.write_all(&p).await.map_err(|e| e.to_string()),
            Err(e) => Err(e.to_string()),
        };
        if let Err(e) = wrote {
            let _ = tokio::fs::remove_file(&path).await;
            return Err(Refused(StatusCode::BAD_REQUEST, format!("The file did not arrive whole: {e}")));
        }
    }
    f.flush().await?;
    started(a.send(path, q.to, true))
}
