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

/// The page of thanks finds everything beside it, and has names and nothing else about anybody.
#[tokio::test]
async fn the_page_of_thanks_is_whole() {
    let dir = std::env::temp_dir().join(format!("ns2-thanks-{}", std::process::id()));
    let app = App::new(dir.clone(), false).unwrap();
    let get = |path: String| {
        let r = Request::get(path).header(header::HOST, "localhost:1").body(Body::empty()).unwrap();
        let app = app.clone();
        async move {
            let r = router(app).oneshot(r).await.unwrap();
            let status = r.status().as_u16();
            (status, String::from_utf8(r.into_body().collect().await.unwrap().to_bytes().to_vec()).unwrap())
        }
    };
    assert_eq!(get("/thanks".into()).await.0, 308);
    let mut all = get("/thanks/".into()).await.1;
    for file in ["thanks.css", "thanksSky.css", "thanks.js", "starHeart.js", "supporters.json"] {
        assert!(all.contains(file), "nobody asks for {file}");
        let (status, text) = get(format!("/thanks/{file}")).await;
        assert_eq!(status, 200, "{file}");
        all += &text;
        if file.ends_with(".json") {
            let list: Value = serde_json::from_str(&text).unwrap();
            assert_eq!(list.as_object().unwrap().len(), 2);
            assert!(list["anonymous"].is_u64() && list["names"].as_array().unwrap().iter().all(|n| n.as_str().is_some_and(|n| !n.is_empty())));
        }
    }
    std::fs::remove_dir_all(dir).unwrap();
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
    /// Takes a file that a job made for the browser: the status, its name and what is in it.
    async fn take(&self, job: u64) -> (u16, String, Vec<u8>) {
        let r = Request::get(format!("/api/ready?job={job}")).header(header::HOST, "localhost:1").body(Body::empty()).unwrap();
        let r = router(self.app.clone()).oneshot(r).await.unwrap();
        let (status, name) = (r.status().as_u16(), r.headers().get(header::CONTENT_DISPOSITION).cloned());
        let body = r.into_body().collect().await.unwrap().to_bytes().to_vec();
        (status, name.map(|n| n.to_str().unwrap().into()).unwrap_or_default(), body)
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
    let title = one["saves"][0]["folder"].as_str().unwrap().rsplit('/').next().unwrap();
    let cover = |t: &str| e.ask(Request::get(format!("/cover/{t}")).header(header::HOST, "localhost:1").body(Body::empty()).unwrap());
    assert_eq!((cover(title).await.0, cover("0100000000009999").await.0, cover("..%2F..%2Fengine.json").await.0), (200, 404, 404));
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

/// The console, and an address where nobody answers.
fn two_places(e: &Engine) -> Vec<std::net::SocketAddrV4> {
    vec!["127.0.0.1:1".parse().unwrap(), e.bench.client.addr.parse().unwrap()]
}

#[tokio::test(flavor = "multi_thread")]
async fn finds_the_console_for_the_page() {
    let e = Engine::new("engine-find").await;
    e.app.places.set(two_places(&e)).unwrap();
    assert_eq!(e.post("/api/find", json!({})).await, (200, json!([e.bench.client.addr])));
    assert_eq!(e.get("/api/state").await["settings"]["console"], "", "a person chooses");
}

/// An engine that was started again after its console got another address.
async fn moved(name: &str, key: impl Fn([u8; 32]) -> [u8; 32], old: &str) -> Engine {
    let bench = Bench::new(name).await;
    let ns2_core::client::Pairing::Known(s) = bench.client.pair().await.unwrap() else { panic!("they know each other") };
    let key: String = key(s.peer_key()).iter().map(|b| format!("{b:02x}")).collect();
    s.close().await;
    let kept = json!({ "settings": { "console": old, "folder": bench.root(), "auto": false }, "console_key": key });
    std::fs::write(bench.client.state.join("engine.json"), kept.to_string()).unwrap();
    let e = Engine { app: App::new(bench.client.state.clone(), false).unwrap(), bench };
    e.app.places.set(two_places(&e)).unwrap();
    tokio::spawn(watch(e.app.clone()));
    e
}

#[tokio::test(flavor = "multi_thread")]
async fn follows_its_console_to_another_address() {
    let e = moved("engine-moved", |k| k, "127.0.0.1:1").await;
    let s = e.until("found again", |s| s["console"]["state"] == "here").await;
    assert_eq!(s["settings"]["console"], json!(e.bench.client.addr));
    let kept = std::fs::read_to_string(e.bench.client.state.join("engine.json")).unwrap();
    assert!(kept.contains(&e.bench.client.addr), "also after the next start: {kept}");
}

#[tokio::test(flavor = "multi_thread")]
async fn does_not_follow_another_console() {
    let e = moved("engine-other", |mut k| { k[0] ^= 1; k }, "127.0.0.1:1").await;
    let named = moved("engine-named", |k| k, "localhost:1").await; // a name is the person's own business
    tokio::time::sleep(Duration::from_secs(7)).await; // the second look comes after 4
    for (e, old) in [(&e, "127.0.0.1:1"), (&named, "localhost:1")] {
        let s = e.get("/api/state").await;
        assert_eq!((&s["settings"]["console"], &s["console"]["state"]), (&json!(old), &json!("away")));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn remembers_which_console_it_was() {
    let e = Engine::new("engine-key").await;
    let key = || serde_json::from_slice::<Value>(&std::fs::read(e.bench.client.state.join("engine.json")).unwrap()).unwrap()["console_key"].clone();
    e.settings(false).await;
    e.until("here", |s| s["console"]["state"] == "here").await;
    assert_eq!(key().as_str().unwrap().len(), 64);
    e.settings(true).await;
    assert!(key().is_string(), "the same console with other settings");
    let other = json!({ "console": "127.0.0.1:1", "folder": e.bench.root(), "auto": false });
    assert_eq!(e.post("/api/settings", other).await.0, 200);
    assert_eq!(key(), Value::Null, "somebody typed another address: perhaps another console");
}

#[tokio::test(flavor = "multi_thread")]
async fn sends_files_and_folders_from_the_browser() {
    let e = Engine::new("engine-send").await;
    e.settings(false).await;
    e.until("here", |s| s["console"]["state"] == "here").await;
    let new_lot = || async { e.post("/api/incoming", json!({})).await.1["lot"].as_u64().unwrap() };
    let file = |lot: u64, path: &str| {
        let r = Request::post(format!("/api/incoming/file?lot={lot}&path={path}")).header(header::HOST, "localhost:1");
        r.body(Body::from("a program")).unwrap()
    };
    let waiting = || std::fs::read_dir(e.bench.client.state.join("incoming")).map_or(0, |d| d.count());
    let on = |p: &str| std::fs::read(e.bench.dir.join("sd/switch").join(p)).ok();

    let lot = new_lot().await;
    for path in ["new.nro", "app/lib/one", "app/.hidden", "%E9%87%91/x"] {
        assert_eq!(e.ask(file(lot, path)).await.0, 200, "{path}");
    }
    for path in ["../x", "app/../../x", "/etc/x", "app//x", "a:b", "a%5Cb", ".", "", "new.nro", "new.nro/x"] {
        assert_eq!(e.ask(file(lot, path)).await.0, 400, "{path}");
    }
    assert_eq!(e.post("/api/send", json!({ "lot": lot, "to": "/switch" })).await.0, 200);
    let s = e.until("sent", |s| s["job"]["running"] == false && s["job"]["id"] == 1).await;
    assert_eq!(s["job"]["result"], "/switch/app, /switch/new.nro, /switch/金 are on the console", "{s}");
    for path in ["new.nro", "app/lib/one", "app/.hidden", "金/x"] {
        assert_eq!(on(path).unwrap(), b"a program", "{path}");
    }
    assert_eq!(on("app/app.nro").unwrap(), b"works", "what was in the folder stays");
    assert_eq!(waiting(), 0, "nothing of it stays here");

    // Nor when it could not be sent, or was given up.
    let lot = new_lot().await;
    e.ask(file(lot, "other.nro")).await;
    assert_eq!(e.post("/api/send", json!({ "lot": lot, "to": "switch" })).await.0, 200);
    let s = e.until("refused", |s| s["job"]["running"] == false && s["job"]["id"] == 2).await;
    assert!(s["job"]["error"].as_str().unwrap().contains("starts with /"), "{s}");
    let lot = new_lot().await;
    e.ask(file(lot, "other.nro")).await;
    e.post("/api/incoming/drop", json!({ "lot": lot })).await;
    assert_eq!(waiting(), 0);
    assert_eq!(e.ask(file(lot, "other.nro")).await.0, 400);
    assert_eq!(e.post("/api/send", json!({ "lot": lot, "to": "/switch" })).await.0, 400);
    let foreign = Request::post("/api/backup").header(header::HOST, "localhost:1").header(header::ORIGIN, "http://evil.example");
    assert_eq!(e.ask(foreign.body(Body::empty()).unwrap()).await.0, StatusCode::FORBIDDEN.as_u16());
}

#[tokio::test(flavor = "multi_thread")]
async fn shows_the_card_and_gives_what_is_on_it_to_the_browser() {
    let e = Engine::new("engine-card").await;
    e.bench.put("switch/app/金庸.txt", b"text");
    e.settings(false).await;
    e.until("here", |s| s["console"]["state"] == "here").await;
    assert_eq!(e.get("/api/card?path=/").await, json!([{ "name": "switch", "folder": true, "left_out": false }]));
    assert_eq!(e.get("/api/card?path=/switch").await, json!([{ "name": "app", "folder": true, "files": 2, "bytes": 9 }]));

    // A folder in one that was just read costs no question; opened again, or after a job, it is read anew.
    let inside = |v: &Value| v.as_array().unwrap().len();
    assert_eq!(inside(&e.get("/api/card?path=/switch/app").await), 2);
    e.bench.put("switch/app/new", b"new");
    assert_eq!(inside(&e.get("/api/card?path=/switch/app").await), 2);
    e.get("/api/card?path=/switch").await;
    assert_eq!(inside(&e.get("/api/card?path=/switch/app").await), 3);
    std::fs::remove_file(e.bench.dir.join("sd/switch/app/new")).unwrap();
    assert_eq!(e.post("/api/get", json!({ "path": "/switch/app/金庸.txt" })).await.0, 200);
    let s = e.until("copied", |s| s["job"]["running"] == false && s["job"]["id"] == 1).await;
    assert_eq!((&s["job"]["file"], &s["job"]["error"]), (&json!("金庸.txt"), &json!(null)), "{s}");
    assert_eq!(e.take(2).await.0, 404, "another job's");
    assert_eq!(inside(&e.get("/api/card?path=/switch/app").await), 2, "after a job");
    let (status, named, body) = e.take(1).await;
    assert_eq!((status, &body[..]), (200, &b"text"[..]));
    assert_eq!(named, "attachment; filename*=UTF-8''%E9%87%91%E5%BA%B8%2E%74%78%74");
    assert_eq!(e.take(1).await.0, 404, "once");

    e.post("/api/get", json!({ "path": "/switch/app" })).await;
    let s = e.until("copied", |s| s["job"]["running"] == false && s["job"]["id"] == 2).await;
    assert_eq!(s["job"]["file"], "app.zip", "{s}");
    let (_, _, body) = e.take(2).await;
    assert!(body.starts_with(b"PK") && body.windows(11).any(|w| w == b"app/app.nro"));
    assert_eq!(std::fs::read_dir(e.bench.client.state.join("incoming")).unwrap().count(), 0, "nothing of it stays here");

    e.post("/api/get", json!({ "path": "/nothing" })).await;
    let s = e.until("refused", |s| s["job"]["running"] == false && s["job"]["id"] == 3).await;
    assert!(s["job"]["error"].is_string() && s["job"]["file"].is_null(), "{s}");
}

#[tokio::test(flavor = "multi_thread")]
async fn leaves_out_what_was_chosen_until_it_is_chosen_again() {
    let e = Engine::new("engine-without").await;
    e.bench.put("roms/big", b"big");
    e.settings(false).await;
    e.until("here", |s| s["console"]["state"] == "here").await;
    let folders = |n: usize| all_names(&ns2_core::versions::all(&e.bench.root()).unwrap()[n]);
    let done = |id: u64| move |s: &Value| s["job"]["running"] == false && s["job"]["id"] == id;
    let next = || std::thread::sleep(Duration::from_millis(1100)); // versions are named after the second
    assert_eq!(e.post("/api/leave-out", json!({ "name": "Roms", "out": true })).await.0, 200);
    assert_eq!(e.get("/api/card?path=/").await[0], json!({ "name": "roms", "folder": true, "left_out": true }));
    e.post("/api/backup", json!({})).await;
    e.until("backed up", done(1)).await;
    assert_eq!(folders(0), ["setup:/switch"]);
    // The next one still knows it, and so does the page.
    next();
    e.bench.put("switch/more", b"more");
    e.post("/api/backup", json!({})).await;
    e.until("backed up", done(2)).await;
    assert_eq!(folders(1), ["setup:/switch"]);
    assert_eq!(e.get("/api/card?path=/").await[0]["left_out"], true);
    e.post("/api/leave-out", json!({ "name": "roms", "out": false })).await;
    next();
    e.post("/api/backup", json!({})).await;
    e.until("backed up", done(3)).await;
    assert_eq!(folders(2), ["setup:/roms", "setup:/switch"]);
    assert_eq!(e.post("/api/leave-out", json!({ "name": "switch/app", "out": true })).await.0, 400);
}
fn all_names(v: &ns2_core::versions::Version) -> Vec<String> {
    v.items.iter().map(|i| i.id.clone()).filter(|i| i.starts_with("setup:")).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn says_what_was_updated() {
    let e = Engine::new("engine-updated").await;
    e.settings(false).await;
    let done = |id: u64| move |s: &Value| s["job"]["running"] == false && s["job"]["id"] == id;
    for (n, system) in ["23.0.1", "23.1.0"].into_iter().enumerate() {
        *e.bench.console.firmware.lock().unwrap() = Some(system.into());
        std::thread::sleep(Duration::from_millis(1100 * n as u64));
        e.post("/api/backup", json!({})).await;
        e.until("backed up", done(n as u64 + 1)).await;
    }
    let v = e.get("/api/versions").await;
    assert_eq!((&v[0]["updated"], &v[0]["changes"], &v[1]["updated"]), (&json!([["System", "23.0.1", "23.1.0"]]), &json!([]), &json!([])));
}

#[cfg(not(windows))]
#[tokio::test(flavor = "multi_thread")]
async fn starts_with_the_computer_and_ends_when_told() {
    let e = Engine::new("engine-autostart").await;
    assert_eq!(e.get("/api/state").await["autostart"], json!(null));
    assert_eq!(e.post("/api/autostart", json!({ "on": true })).await.0, 400, "not where nobody logs in");
    let file = e.bench.dir.join("autostart/entry");
    let _ = e.app.autostart.set(crate::autostart::Autostart::at(file.clone(), vec!["/new/place".into()]));
    assert_eq!(e.post("/api/autostart", json!({ "on": true })).await.0, 200);
    assert_eq!(e.get("/api/state").await["autostart"], true);
    std::fs::write(&file, "/old/place").unwrap();
    e.app.renew_autostart();
    assert!(std::fs::read_to_string(&file).unwrap().contains("/new/place"), "the program was moved");
    e.post("/api/autostart", json!({ "on": false })).await;
    e.app.renew_autostart();
    assert!(!file.exists());
    assert_eq!(e.post("/api/quit", json!({})).await.0, 200);
    tokio::time::timeout(Duration::from_secs(1), e.app.quit.notified()).await.expect("it ends");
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
    assert_eq!(names, ["status", "backups", "backup", "restore", "list", "send", "get", "stop"]);

    let (ok, text) = e.tool("backup", json!({})).await;
    assert!(ok && text.contains("Backed up"), "{text}");
    let (ok, text) = e.tool("backups", json!({})).await;
    let version = serde_json::from_str::<Value>(&text).unwrap()[0]["name"].clone();
    assert!(ok && version.is_string());
    let (ok, text) = e.tool("list", json!({ "path": "/switch" })).await;
    assert!(ok && text.contains("app/app.nro"), "{text}");
    let to = e.bench.dir.join("here");
    let (ok, text) = e.tool("get", json!({ "path": "/switch/app", "to": to })).await;
    assert!(ok && std::fs::read(to.join("app/app.nro")).unwrap() == b"works", "{text}");
    assert!(!e.tool("get", json!({ "path": "/switch/app", "to": to })).await.0, "nothing is replaced");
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
