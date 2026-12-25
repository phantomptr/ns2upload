//! The engine's calls and MCP, from the outside, against the stand-in console.
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use http_body_util::BodyExt;
use ns2_core::stand_in::Bench;
use serde_json::{json, Value};
use tower::ServiceExt;

use crate::app::{watch, App};
use crate::web::router;

struct Engine {
    bench: Bench,
    app: Arc<App>,
}

impl Engine {
    /// A console that knows this engine, with a game's save and a program.
    async fn new(name: &str) -> Self {
        let bench = Bench::new(name).await;
        bench.put("switch/app/app.nro", b"works");
        bench.save(7, "Anna", 1, b"level 1");
        let app = App::new(bench.client.state.clone(), false).unwrap();
        let e = Self { bench, app };
        tokio::spawn(watch(e.app.clone()));
        e
    }
    async fn settings(&self, auto: bool) {
        let s = json!({ "console": self.bench.client.addr, "folder": self.bench.root(), "auto": auto });
        assert_eq!(self.post("/api/settings", s).await.0, 200);
    }
    async fn ask(&self, r: Request<Body>) -> (u16, Value) {
        let r = router(self.app.clone()).oneshot(r).await.unwrap();
        let status = r.status().as_u16();
        let body = r.into_body().collect().await.unwrap().to_bytes();
        (status, serde_json::from_slice(&body).unwrap_or_else(|_| json!(String::from_utf8_lossy(&body))))
    }
    async fn get(&self, path: &str) -> Value {
        let (status, v) = self.ask(Request::get(path).header(header::HOST, "localhost:1").body(Body::empty()).unwrap()).await;
        assert_eq!(status, 200, "{path}: {v}");
        v
    }
    async fn post(&self, path: &str, body: Value) -> (u16, Value) {
        let r = Request::post(path).header(header::HOST, "localhost:1").header(header::CONTENT_TYPE, "application/json");
        self.ask(r.body(Body::from(body.to_string())).unwrap()).await
    }
    /// The state once `ready` says so.
    async fn until(&self, what: &str, ready: impl Fn(&Value) -> bool) -> Value {
        for _ in 0..200 {
            let s = self.get("/api/state").await;
            if ready(&s) {
                return s;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        panic!("never {what}: {}", self.get("/api/state").await);
    }
    async fn tool(&self, name: &str, args: Value) -> (bool, String) {
        let q = json!({ "jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": { "name": name, "arguments": args } });
        let (status, v) = self.post("/mcp", q).await;
        assert_eq!((status, &v["id"]), (200, &json!(5)));
        (v["result"]["isError"] == false, v["result"]["content"][0]["text"].as_str().unwrap().into())
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn backs_up_when_the_console_comes_and_puts_back() {
    let e = Engine::new("engine").await;
    assert_eq!(e.get("/api/state").await["console"]["state"], "unset");
    e.settings(true).await;
    let done = |s: &Value| s["job"]["running"] == false && s["job"]["id"] != 0;
    let s = e.until("backed up by itself", done).await;
    assert_eq!((&s["job"]["kind"], &s["job"]["error"], &s["job"]["result"]), (&json!("backup"), &json!(null), &json!("Backed up")));
    let s = e.until("here", |s| s["console"]["state"] == "here").await;
    assert_eq!(s["console"]["name"], "Switch 2");

    let v = e.get("/api/versions").await;
    assert_eq!((v.as_array().unwrap().len(), &v[0]["saves"], &v[0]["first"]), (1, &json!(1), &json!(true)));
    let name = v[0]["name"].as_str().unwrap().replace(' ', "%20");
    let one = e.get(&format!("/api/version?name={name}")).await;
    assert_eq!(one["saves"][0]["name"], "Kart (Anna)");
    let files = e.get(&format!("/api/files?name={name}&path=setup/switch")).await;
    assert_eq!(files, json!([{ "name": "app", "folder": true, "files": 1, "bytes": 5 }]));

    // It stays one visit: the console is not backed up again and again.
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(e.get("/api/state").await["job"]["id"], 1);

    e.bench.put("switch/app/app.nro", b"BROKEN");
    let (status, r) = e.post("/api/restore", json!({ "version": v[0]["name"], "what": "setup/switch/app" })).await;
    assert_eq!((status, &r["job"]), (200, &json!(2)));
    assert_eq!(e.post("/api/backup", json!({})).await.0, 409, "one at a time");
    let s = e.until("put back", |s| s["job"]["running"] == false).await;
    assert!(s["job"]["result"].as_str().unwrap().starts_with("/switch/app is back"), "{s}");
    assert_eq!(std::fs::read(e.bench.dir.join("sd/switch/app/app.nro")).unwrap(), b"works");

    for what in ["../../etc", "/etc", "setup/../../x", ""] {
        let (status, _) = e.post("/api/restore", json!({ "version": "..", "what": what })).await;
        assert_eq!(status, 400);
    }
    assert_eq!(e.post("/api/restore", json!({ "version": v[0]["name"], "what": "../x" })).await.0, 400);
}

#[tokio::test(flavor = "multi_thread")]
async fn sends_a_file_from_the_browser() {
    let e = Engine::new("engine-send").await;
    e.settings(false).await;
    e.until("here", |s| s["console"]["state"] == "here").await;
    let send = |name: &str| {
        let r = Request::post(format!("/api/send?to=/switch&name={name}")).header(header::HOST, "localhost:1");
        r.body(Body::from("a program")).unwrap()
    };
    assert_eq!(e.ask(send("new.nro")).await.0, 200);
    let s = e.until("sent", |s| s["job"]["running"] == false && s["job"]["id"] == 1).await;
    assert_eq!(s["job"]["result"], "/switch/new.nro is on the console", "{s}");
    assert_eq!(std::fs::read(e.bench.dir.join("sd/switch/new.nro")).unwrap(), b"a program");
    let waiting = || std::fs::read_dir(e.bench.client.state.join("incoming")).unwrap().count();
    assert_eq!(waiting(), 0, "nothing of it stays here");
    // Nor when it could not be sent.
    let r = Request::post("/api/send?to=switch&name=other.nro").header(header::HOST, "localhost:1");
    assert_eq!(e.ask(r.body(Body::from("a program")).unwrap()).await.0, 200);
    let s = e.until("refused", |s| s["job"]["running"] == false && s["job"]["id"] == 2).await;
    assert!(s["job"]["error"].as_str().unwrap().contains("starts with /"), "{s}");
    assert_eq!(waiting(), 0);
    for name in ["..%2Fx", ".hidden", "a:b", ""] {
        assert_eq!(e.ask(send(name)).await.0, 400, "{name}");
    }
    let foreign = Request::post("/api/backup").header(header::HOST, "localhost:1").header(header::ORIGIN, "http://evil.example");
    assert_eq!(e.ask(foreign.body(Body::empty()).unwrap()).await.0, StatusCode::FORBIDDEN.as_u16());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_drive_that_is_not_connected_is_not_an_empty_folder() {
    let e = Engine::new("engine-drive").await;
    e.settings(false).await;
    assert_eq!(e.get("/api/versions").await, json!([]), "a folder that was never used is empty");
    let done = |id: u64| move |s: &Value| s["job"]["running"] == false && s["job"]["id"] == id;
    e.post("/api/backup", json!({})).await;
    assert_eq!(e.until("backed up", done(1)).await["job"]["error"], json!(null));
    let (here, away) = (e.bench.root(), e.bench.dir.join("away"));
    std::fs::rename(&here, &away).unwrap();
    for mount_point in [false, true] {
        if mount_point {
            std::fs::create_dir(&here).unwrap(); // where a drive is to be, there is an empty folder without it
        }
        let r = Request::get("/api/versions").header(header::HOST, "localhost:1").body(Body::empty()).unwrap();
        let (status, why) = e.ask(r).await;
        assert!(status == 400 && why["error"].as_str().unwrap().contains("connect it"), "{why}");
        e.post("/api/backup", json!({})).await;
        let s = e.until("refused", done(2 + u64::from(mount_point))).await;
        assert!(s["job"]["error"].as_str().unwrap().contains("connect it"), "{s}");
    }
    assert_eq!(std::fs::read_dir(&here).unwrap().count(), 0, "nothing was begun there");
    std::fs::remove_dir(&here).unwrap();
    std::fs::rename(&away, &here).unwrap();
    assert_eq!(e.get("/api/versions").await.as_array().unwrap().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn speaks_mcp() {
    let e = Engine::new("engine-mcp").await;
    e.settings(false).await;
    let (_, v) = e.post("/mcp", json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {} })).await;
    assert_eq!(v["result"]["serverInfo"]["name"], "ns2upload");
    let (status, _) = e.post("/mcp", json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })).await;
    assert_eq!(status, 202);
    let (_, v) = e.post("/mcp", json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" })).await;
    let names: Vec<_> = v["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_string()).collect();
    assert_eq!(names, ["status", "backups", "backup", "restore", "list", "send", "stop"]);

    let (ok, text) = e.tool("backup", json!({})).await;
    assert!(ok && text.contains("Backed up"), "{text}");
    let (ok, text) = e.tool("backups", json!({})).await;
    let version = serde_json::from_str::<Value>(&text).unwrap()[0]["name"].clone();
    assert!(ok && version.is_string());
    let (ok, text) = e.tool("list", json!({ "path": "/switch" })).await;
    assert!(ok && text.contains("app/app.nro"), "{text}");
    e.bench.console.refuse.store(true, std::sync::atomic::Ordering::SeqCst);
    e.bench.put("switch/app/app.nro", b"another one");
    // It answers as soon as a person has to press the button, or with the end when that came first.
    let (ok, text) = e.tool("restore", json!({ "version": version, "what": "setup/switch" })).await;
    assert!(if ok { text.contains("Press X on the console") } else { text.contains("refused on the console") }, "{text}");
    e.until("refused", |s| s["job"]["error"].as_str().is_some_and(|e| e.contains("refused on the console"))).await;
    assert!(!e.tool("restore", json!({})).await.0 && !e.tool("nothing", json!({})).await.0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_console_that_is_always_there_is_backed_up_after_a_game() {
    let e = Engine::new("engine-background").await;
    let game = |g| *e.bench.console.background.lock().unwrap() = Some(g);
    game(0);
    e.settings(true).await;
    let done = |id: u64| move |s: &Value| s["job"]["running"] == false && s["job"]["id"] == id;
    e.until("backed up when it came", done(1)).await;
    let s = e.until("here", |s| s["console"]["state"] == "here").await;
    assert_eq!(s["console"]["background"], true);
    let v = e.get("/api/versions").await;
    let (status, why) = e.post("/api/restore", json!({ "version": v[0]["name"], "what": "setup/switch/app" })).await;
    assert!(status == 400 && why["error"].as_str().unwrap().contains("open NS2Upload on the console"), "{why}");

    game(0x0100_0000_0000_1000);
    e.bench.save(7, "Anna", 2, b"level 2");
    tokio::time::sleep(Duration::from_millis(2500)).await;
    assert_eq!(e.get("/api/state").await["job"]["id"], 1, "not while somebody plays");
    game(0);
    let s = e.until("backed up after the game", done(2)).await;
    assert_eq!(s["job"]["result"], "Backed up");

    // The program is opened: as ever, a backup, and things can be put back.
    *e.bench.console.background.lock().unwrap() = None;
    e.settings(true).await; // looks again, as when the helper changes
    e.until("backed up when it was opened", done(3)).await;
}

#[test]
fn when_a_backup_is_due() {
    use crate::app::due;
    let h = |hours: u64| Duration::from_secs(hours * 3600);
    assert!(due(5, 0, false, h(0)) && due(0, 0, true, h(1)) && due(0, 0, false, h(7)) && due(5, 5, false, h(25)));
    assert!(!due(0, 0, true, h(0)) && !due(0, 0, false, h(5)) && !due(0, 5, false, h(7)) && !due(5, 6, false, h(1)));
}
