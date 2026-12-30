//! New versions of NS2Upload: looks for them, and on a click puts this computer's program and the console's in place.
//!
//! GitHub is asked first, at github.com, then at api.github.com, which gets through in some networks where the other
//! does not, and then SourceForge, where every release is copied to. Whoever answers is believed only with our signature
//! on `latest.json`, which has the SHA-256 of every file. So no place can bring in a file that is not ours, and an old
//! list only says that there is nothing new.
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::{engine::general_purpose::STANDARD, Engine as _};
use ns2_core::{transfer, Res};
use reqwest::{header::ACCEPT, Client, Response};
use ring::{digest, signature};
use serde::{Deserialize, Serialize};
use tokio::io::AsyncWriteExt;

use crate::app::{now, App, Busy, Console};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Set for a program that takes the place of the one before: that one may need a moment to let go of the port.
pub const AGAIN: &str = "NS2UPLOAD_AGAIN";
/// Public keys, Ed25519, any of which may have signed. tools/sign_update.sh checks with them too. A new key goes in here
/// one version before it is used.
const KEYS: &[&str] = &["SNyVZc5+TQ751pKBHsCssw8aS9uuaudF/iElh8CIdyw="];
const LIST: &str = "latest.json";
const CONSOLE: &str = "console";
const DAY: u64 = 24 * 60 * 60;
/// Beside the program, so that files only have to be renamed; gone after the next start.
const WORK: &str = "ns2upload-update";

/// What a place's programs are called in `latest.json`; None: no release has one for this system.
fn system() -> Option<&'static str> {
    Some(match (std::env::consts::OS, std::env::consts::ARCH) {
        ("linux", "x86_64") => "linux-x64",
        ("linux", "aarch64") => "linux-arm64",
        ("macos", _) => "macos",
        ("windows", "x86_64") => "windows-x64",
        _ => return None,
    })
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Place {
    GitHub,
    /// The same files at GitHub's other address.
    Api,
    SourceForge,
}
impl Place {
    fn name(self) -> &'static str {
        if self == Self::SourceForge { "SourceForge" } else { "GitHub" }
    }
}
/// In the order they are asked. What the person chose goes first, and the others still help out.
fn order(chosen: &str) -> [Place; 3] {
    use Place::*;
    if chosen == "sourceforge" { [SourceForge, GitHub, Api] } else { [GitHub, Api, SourceForge] }
}

#[derive(Clone)]
pub struct Places {
    pub github: String,
    pub api: String,
    pub sourceforge: String,
    pub keys: Vec<String>,
    /// Nothing but HTTPS, also after a redirect. Off only in tests.
    pub https: bool,
    /// How long a place may say nothing.
    pub patience: Duration,
}
impl Default for Places {
    fn default() -> Self {
        let p = Self {
            github: "https://github.com/phantomptr/ns2upload".into(),
            api: "https://api.github.com/repos/phantomptr/ns2upload".into(),
            sourceforge: "https://downloads.sourceforge.net/project/phantomptr/NS2Upload".into(),
            keys: KEYS.iter().map(|k| k.to_string()).collect(),
            https: true,
            patience: Duration::from_secs(15),
        };
        #[cfg(feature = "try-update")]
        let p = {
            let set = |n: &str, or: String| std::env::var(format!("NS2UPLOAD_TRY_{n}")).unwrap_or(or);
            Self {
                github: set("GITHUB", p.github),
                api: set("API", p.api),
                sourceforge: set("SOURCEFORGE", p.sourceforge),
                keys: vec![set("KEY", String::new())],
                https: false,
                patience: Duration::from_secs(3),
            }
        };
        p
    }
}

#[derive(Deserialize, Clone, Debug)]
struct File {
    name: String,
    sha256: String,
    size: u64,
}
/// `latest.json`; tools/package.sh writes it.
#[derive(Deserialize, Clone, Debug)]
pub struct Release {
    version: String,
    files: std::collections::HashMap<String, File>,
}

/// "0.0.10" is newer than "0.0.9". None: not a version of ours.
fn number(v: &str) -> Option<[u32; 3]> {
    let mut n = v.split('.').map(|p| p.parse().ok());
    let three = [n.next()??, n.next()??, n.next()??];
    n.next().is_none().then_some(three)
}
pub fn newer(a: &str, than: &str) -> bool {
    matches!((number(a), number(than)), (Some(a), Some(b)) if a > b)
}

fn signed(keys: &[String], list: &[u8], sig: &[u8]) -> bool {
    let Ok(sig) = STANDARD.decode(sig.trim_ascii()) else { return false };
    let mut keys = keys.iter().filter_map(|k| STANDARD.decode(k).ok());
    keys.any(|k| signature::UnparsedPublicKey::new(&signature::ED25519, k).verify(list, &sig).is_ok())
}

fn plain(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('.') && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

impl Places {
    fn client(&self) -> Res<Client> {
        // Says what asks and nothing else: GitHub refuses a request without it.
        let c = Client::builder().user_agent("ns2upload").https_only(self.https);
        Ok(c.connect_timeout(self.patience).read_timeout(self.patience).build()?)
    }

    /// Opens a file of a release; without a version, of the newest.
    async fn open(&self, c: &Client, place: Place, version: Option<&str>, name: &str) -> Res<Response> {
        let ask = match place {
            Place::GitHub => c.get(match version {
                None => format!("{}/releases/latest/download/{name}", self.github),
                Some(v) => format!("{}/releases/download/v{v}/{name}", self.github),
            }),
            Place::SourceForge => c.get(match version {
                None => format!("{}/{name}", self.sourceforge),
                Some(v) => format!("{}/{v}/{name}", self.sourceforge),
            }),
            Place::Api => {
                #[derive(Deserialize)]
                struct Asset {
                    id: u64,
                    name: String,
                }
                #[derive(Deserialize)]
                struct Assets {
                    assets: Vec<Asset>,
                }
                let which = version.map_or("latest".into(), |v| format!("tags/v{v}"));
                let r = c.get(format!("{}/releases/{which}", self.api)).header(ACCEPT, "application/vnd.github+json");
                let all: Assets = serde_json::from_slice(&small(good(r.send().await?)?, 4 << 20).await?)?;
                let one = all.assets.iter().find(|a| a.name == name).ok_or_else(|| format!("it has no {name}"))?;
                c.get(format!("{}/releases/assets/{}", self.api, one.id)).header(ACCEPT, "application/octet-stream")
            }
        };
        good(ask.send().await?)
    }

    async fn list(&self, c: &Client, place: Place) -> Res<Release> {
        let list = small(self.open(c, place, None, LIST).await?, 64 << 10).await?;
        let sig = small(self.open(c, place, None, &format!("{LIST}.sig")).await?, 1 << 10).await?;
        if !signed(&self.keys, &list, &sig) {
            return Err("its list of files does not have our signature".into());
        }
        let r: Release = serde_json::from_slice(&list)?;
        if number(&r.version).is_none() || !r.files.values().all(|f| plain(&f.name)) {
            return Err("its list of files makes no sense".into());
        }
        Ok(r)
    }

    /// The newest release and who told of it. SourceForge gets its copies later: who chose it still hears of what only
    /// GitHub has.
    async fn newest(&self, chosen: &str) -> Res<(Release, Place)> {
        let all = order(chosen);
        if all[0] != Place::SourceForge {
            return self.first(&all).await;
        }
        match tokio::join!(self.first(&all[..1]), self.first(&all[1..])) {
            (Ok(s), Ok(g)) => Ok(if newer(&g.0.version, &s.0.version) { g } else { s }),
            (Err(_), Ok(g)) => Ok(g),
            (s, _) => s,
        }
    }
    /// What the first one says that answers. When nobody does, the reason is that of the first one.
    async fn first(&self, places: &[Place]) -> Res<(Release, Place)> {
        let c = self.client()?;
        let mut why = None;
        for &place in places {
            // The limit is for all of it: a place that sends a byte now and then is no better than a silent one.
            match tokio::time::timeout(self.patience * 2, self.list(&c, place)).await {
                Ok(Ok(r)) => return Ok((r, place)),
                Ok(Err(e)) => why.get_or_insert(format!("{}: {}", place.name(), reason(&*e))),
                Err(_) => why.get_or_insert(format!("{}: no answer", place.name())),
            };
        }
        Err(why.unwrap_or_default().into())
    }

    /// Downloads a file of `r` to `to`, from the next place when one fails, crawls or has something else.
    async fn fetch(&self, r: &Release, f: &File, chosen: &str, to: &Path, seen: impl Fn(u64)) -> Res<()> {
        let c = self.client()?;
        let (mut why, places) = (None, order(chosen));
        for place in places {
            let last = place == places[2];
            match self.copy(&c, place, r, f, to, !last, &seen).await {
                Ok(()) => return Ok(()),
                Err(e) => why.get_or_insert(format!("{}: {}", place.name(), reason(&*e))),
            };
        }
        Err(why.unwrap_or_default().into())
    }
    #[allow(clippy::too_many_arguments)]
    async fn copy(&self, c: &Client, place: Place, r: &Release, f: &File, to: &Path, hurry: bool, seen: &impl Fn(u64)) -> Res<()> {
        let mut from = self.open(c, place, Some(&r.version), &f.name).await?;
        let mut file = tokio::fs::File::create(to).await?;
        let (mut sum, mut bytes) = (digest::Context::new(&digest::SHA256), 0u64);
        // At least 20 KB a second in every minute, when somebody else can still be asked.
        let mut minute = (Instant::now(), 0);
        while let Some(part) = from.chunk().await? {
            bytes += part.len() as u64;
            if bytes > f.size {
                break;
            }
            sum.update(&part);
            file.write_all(&part).await?;
            seen(bytes);
            if hurry && minute.0.elapsed() > Duration::from_secs(60) {
                if bytes - minute.1 < 60 * 20_000 {
                    return Err("too slow".into());
                }
                minute = (Instant::now(), bytes);
            }
        }
        file.flush().await?;
        let sum: String = sum.finish().as_ref().iter().map(|b| format!("{b:02x}")).collect();
        if bytes != f.size || sum != f.sha256 {
            return Err(format!("{} did not arrive as it should be", f.name).into());
        }
        Ok(())
    }
}

fn good(r: Response) -> Res<Response> {
    if r.status().is_success() { Ok(r) } else { Err(format!("it answered {}", r.status()).into()) }
}
async fn small(mut r: Response, most: usize) -> Res<Vec<u8>> {
    let mut all = vec![];
    while let Some(part) = r.chunk().await? {
        all.extend_from_slice(&part);
        if all.len() > most {
            return Err("its answer is too long".into());
        }
    }
    Ok(all)
}
/// In a few words, without the address: "no answer" says more than what each layer below adds.
fn reason(e: &(dyn std::error::Error + Send + Sync + 'static)) -> String {
    match e.downcast_ref::<reqwest::Error>() {
        Some(r) if r.is_timeout() || r.is_connect() || r.is_request() => "no answer".into(),
        Some(_) => "the connection broke".into(),
        None => e.to_string(),
    }
}

/// Takes the programs named in `want` out of a download, whatever folder they are in there, and puts them into `to`.
fn unpack(archive: &Path, want: &[&str], to: &Path) -> Res<()> {
    let mut left: Vec<&str> = want.to_vec();
    let mut take = |path: &Path, from: &mut dyn Read| -> Res<()> {
        let Some(i) = left.iter().position(|w| path.file_name().is_some_and(|n| n == *w)) else { return Ok(()) };
        let mut out = std::fs::File::create_new(to.join(left.remove(i)))?;
        std::io::copy(from, &mut out)?;
        #[cfg(unix)]
        out.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o755))?;
        Ok(out.sync_all()?)
    };
    let file = std::fs::File::open(archive)?;
    if archive.extension().is_some_and(|e| e == "zip") {
        let mut z = ::zip::ZipArchive::new(file)?;
        for i in 0..z.len() {
            let mut f = z.by_index(i)?;
            if f.is_file() {
                let path = PathBuf::from(f.name()?.into_owned());
                take(&path, &mut f)?;
            }
        }
    } else {
        for f in tar::Archive::new(flate2::read::GzDecoder::new(file)).entries()? {
            let mut f = f?;
            if f.header().entry_type().is_file() {
                let path = f.path()?.into_owned();
                take(&path, &mut f)?;
            }
        }
    }
    if left.is_empty() { Ok(()) } else { Err(format!("the download has no {}", left.join(" and no ")).into()) }
}

/// Puts `new` in the place of `now`, which may be running, and keeps that one as `old`.
fn exchange(now: &Path, new: &Path, old: &Path) -> std::io::Result<()> {
    if cfg!(windows) {
        // A running program can be renamed there, not replaced.
        std::fs::rename(now, old)?;
        return std::fs::rename(new, now).inspect_err(|_| {
            let _ = std::fs::rename(old, now);
        });
    }
    std::fs::copy(now, old)?;
    std::fs::rename(new, now) // at no moment is there none
}

/// What the page shows about all this.
#[derive(Serialize, Clone, Default)]
pub struct News {
    /// A version newer than this one.
    pub newest: Option<String>,
    /// Who told of it.
    pub from: &'static str,
    /// When somebody last answered, in seconds since 1970.
    pub looked: u64,
    /// Why it was not installed.
    pub error: Option<String>,
    /// It is being put in place: what happens right now, and how far the download is.
    pub doing: Option<&'static str>,
    pub bytes: u64,
    pub total: u64,
}

/// Looks once a day, unless that is switched off.
pub async fn watch(app: Arc<App>) {
    clean(&app.program);
    // Not in the first seconds: the console comes first, and a program that is only tried out asks nobody.
    let mut wait = Duration::from_secs(20);
    loop {
        tokio::time::sleep(wait).await;
        wait = Duration::from_secs(60 * 60);
        let looked = app.news.lock().unwrap().looked;
        if !app.settings.lock().unwrap().no_updates && now().saturating_sub(looked) >= DAY {
            let _ = app.look_for_update().await;
        }
    }
}

/// What the update before left: its old program may still be ending.
fn clean(program: &Path) {
    let Some(work) = program.parent().map(|p| p.join(WORK)) else { return };
    std::thread::spawn(move || {
        for _ in 0..20 {
            if !work.exists() || std::fs::remove_dir_all(&work).is_ok() {
                return;
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    });
}

impl App {
    pub async fn look_for_update(&self) -> Res<()> {
        let chosen = self.settings.lock().unwrap().update_from.clone();
        let (r, place) = self.places_for_updates.newest(&chosen).await?;
        let mut news = self.news.lock().unwrap();
        news.newest = newer(&r.version, VERSION).then(|| r.version.clone());
        (news.from, news.looked) = (place.name(), now());
        *self.release.lock().unwrap() = Some(r);
        Ok(())
    }

    /// Puts the newest version in the place of this program and starts it.
    pub fn update(self: &Arc<Self>) -> Res<()> {
        let release = self.release.lock().unwrap().clone().filter(|r| newer(&r.version, VERSION)).ok_or("there is no new version")?;
        {
            let mut news = self.news.lock().unwrap();
            if news.doing.is_some() {
                return Ok(());
            }
            (news.doing, news.error, news.bytes, news.total) = (Some("Downloading"), None, 0, 0);
        }
        let app = self.clone();
        tokio::spawn(async move {
            let r = app.put_in_place(&release).await;
            if let Err(e) = r {
                clean(&app.program);
                let mut news = app.news.lock().unwrap();
                (news.doing, news.error) = (None, Some(format!("{} was not installed. {e}", release.version)));
            }
        });
        Ok(())
    }

    async fn put_in_place(self: &Arc<Self>, r: &Release) -> Res<()> {
        let f = system().and_then(|s| r.files.get(s)).ok_or("There is no download for this system")?;
        let dir = self.program.parent().ok_or("The program has no folder")?;
        let (work, new, old) = (dir.join(WORK), dir.join(WORK).join("new"), dir.join(WORK).join("old"));
        let refused = |e| format!("NS2Upload cannot change its own folder, {}: {e}. Download the new version yourself", dir.display());
        if work.exists() {
            std::fs::remove_dir_all(&work).map_err(refused)?;
        }
        std::fs::create_dir(&work).and_then(|()| std::fs::create_dir(&new)).and_then(|()| std::fs::create_dir(&old)).map_err(refused)?;
        let archive = work.join(&f.name);
        self.news.lock().unwrap().total = f.size;
        let chosen = self.settings.lock().unwrap().update_from.clone();
        self.places_for_updates.fetch(r, f, &chosen, &archive, |n| self.news.lock().unwrap().bytes = n).await?;

        self.news.lock().unwrap().doing = Some("Checking");
        let exe = std::env::consts::EXE_SUFFIX;
        let (page, tool) = (format!("ns2upload{exe}"), format!("ns2{exe}"));
        let (a, to, want) = (archive.clone(), new.clone(), [page.clone(), tool.clone()]);
        tokio::task::spawn_blocking(move || unpack(&a, &[&want[0], &want[1]], &to)).await??;
        // One that does not run on this system must not take the place of one that does.
        let mut try_it = tokio::process::Command::new(new.join(&page));
        #[cfg(windows)]
        try_it.creation_flags(NO_WINDOW);
        let said = tokio::time::timeout(Duration::from_secs(30), try_it.arg("--version").stdin(std::process::Stdio::null()).kill_on_drop(true).output());
        let said = said.await.map_err(|_| "The new program does not start here")?.map_err(|e| format!("The new program does not start here: {e}"))?;
        if String::from_utf8_lossy(&said.stdout).trim() != format!("ns2upload {}", r.version) {
            return Err("The new program does not start here".into());
        }

        self.news.lock().unwrap().doing = Some("Waiting for the console's job to end");
        // From here on no other job starts.
        let none = loop {
            match self.last_job() {
                Some(j) => break j,
                None => tokio::time::sleep(Duration::from_millis(500)).await,
            }
        };
        self.news.lock().unwrap().doing = Some("Starting the new version");
        // `ns2` first: when that fails, nothing has happened to what runs here.
        let beside = dir.join(&tool);
        let undo = beside.exists();
        if undo {
            exchange(&beside, &new.join(&tool), &old.join(&tool)).map_err(refused)?;
        }
        if let Err(e) = exchange(&self.program, &new.join(&page), &old.join(&page)) {
            if undo {
                let _ = exchange(&beside, &old.join(&tool), &new.join(&tool));
            }
            return Err(refused(e).into());
        }
        std::mem::forget(none); // no other job until the end
        self.again.store(true, Relaxed);
        self.quit.notify_one();
        Ok(())
    }

    /// Sends the console's program of this version to where it is on the card.
    pub fn update_console(self: &Arc<Self>) -> Result<u64, Busy> {
        let app = self.clone();
        self.start("console", String::new(), move |c| async move {
            let ours = |a: &App| a.release.lock().unwrap().clone().filter(|r| r.version == VERSION);
            if ours(&app).is_none() {
                app.look_for_update().await?;
            }
            let r = ours(&app).ok_or("Update NS2Upload on this computer first")?;
            let f = r.files.get(CONSOLE).ok_or("This version has no program for the console")?;
            let (_, dir) = app.incoming()?;
            let file = dir.0.join("ns2upload.nro");
            let chosen = app.settings.lock().unwrap().update_from.clone();
            app.places_for_updates.fetch(&r, f, &chosen, &file, |_| {}).await?;
            for folder in folders(&transfer::list(&c, "/switch").await?) {
                transfer::send(&c, &file, &folder).await?;
            }
            let background = matches!(*app.console.lock().unwrap(), Console::Here { background: true, .. });
            let how = if background { "Open NS2Upload there once" } else { "Close NS2Upload there with + and open it again" };
            Ok(format!("NS2Upload {VERSION} is on the console. {how}"))
        })
    }
}

/// Where the console's program is, among the files in /switch. Not there: where the guide says it goes.
fn folders(files: &[(String, u64)]) -> Vec<String> {
    let mut all: Vec<_> = files
        .iter()
        .filter_map(|(path, _)| {
            let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
            name.eq_ignore_ascii_case("ns2upload.nro").then(|| format!("/switch/{folder}").trim_end_matches('/').to_string())
        })
        .collect();
    if all.is_empty() {
        all.push("/switch".into());
    }
    all
}

#[cfg(windows)]
const NO_WINDOW: u32 = 0x0800_0000;

/// Starts the program that is in the place of this one now, with the same options.
pub fn start_again(program: &Path) -> Res<()> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let mut c = std::process::Command::new(program);
    c.args(&args).env(AGAIN, "1");
    #[cfg(unix)]
    {
        // In the same process: a service manager and a terminal keep what they started.
        Err(std::os::unix::process::CommandExt::exec(&mut c).into())
    }
    #[cfg(not(unix))]
    {
        #[cfg(windows)]
        if args.iter().any(|a| a == "--background") {
            std::os::windows::process::CommandExt::creation_flags(&mut c, NO_WINDOW);
        }
        c.spawn()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::io::Write;
    use std::sync::Mutex;

    use axum::http::{StatusCode, Uri};
    use ns2_core::stand_in::Bench;
    use ring::signature::{Ed25519KeyPair, KeyPair};
    use serde_json::json;

    use super::*;

    const NEW: &str = "99.0.1";

    fn key(seed: u8) -> Ed25519KeyPair {
        Ed25519KeyPair::from_seed_unchecked(&[seed; 32]).unwrap()
    }
    fn hex(b: &[u8]) -> String {
        digest::digest(&digest::SHA256, b).as_ref().iter().map(|b| format!("{b:02x}")).collect()
    }
    fn a_folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ns2-update-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// What one place has, by path, and what it was asked for.
    #[derive(Clone, Default)]
    struct Server(Arc<Mutex<Shelf>>);
    type Shelf = (HashMap<String, Vec<u8>>, Vec<String>);
    impl Server {
        async fn start(&self) -> String {
            let me = self.clone();
            let answer = move |uri: Uri| async move {
                let mut s = me.0.lock().unwrap();
                s.1.push(uri.path().into());
                s.0.get(uri.path()).cloned().ok_or(StatusCode::NOT_FOUND)
            };
            let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let at = format!("http://{}", l.local_addr().unwrap());
            tokio::spawn(async move { axum::serve(l, axum::Router::new().fallback(answer)).await });
            at
        }
        fn put(&self, path: &str, what: impl Into<Vec<u8>>) {
            self.0.lock().unwrap().0.insert(path.into(), what.into());
        }
        fn asked(&self) -> Vec<String> {
            std::mem::take(&mut self.0.lock().unwrap().1)
        }
    }
    /// Takes connections and never says a word: how a network that lets nothing through looks.
    async fn silent() -> String {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let at = format!("http://{}", l.local_addr().unwrap());
        tokio::spawn(async move {
            let mut all = vec![];
            while let Ok(c) = l.accept().await {
                all.push(c);
            }
        });
        at
    }

    /// The three places with one release in each, as its own server lays it out.
    struct World {
        github: Server,
        api: Server,
        sourceforge: Server,
        places: Places,
    }
    impl World {
        async fn new(version: &str, files: &[(&str, &str, &[u8])]) -> Self {
            let (github, api, sourceforge) = (Server::default(), Server::default(), Server::default());
            let list: serde_json::Map<_, _> =
                files.iter().map(|(id, name, b)| (id.to_string(), json!({ "name": name, "sha256": hex(b), "size": b.len() }))).collect();
            let list = json!({ "version": version, "files": list }).to_string().into_bytes();
            let sig = STANDARD.encode(key(1).sign(&list)) + "\n";
            let mut assets = vec![];
            let ours = [("", LIST, &list[..]), ("", "latest.json.sig", sig.as_bytes())];
            for (id, (_, name, b)) in ours.iter().chain(files).enumerate() {
                github.put(&format!("/releases/latest/download/{name}"), *b);
                github.put(&format!("/releases/download/v{version}/{name}"), *b);
                api.put(&format!("/releases/assets/{id}"), *b);
                assets.push(json!({ "id": id, "name": name }));
                sourceforge.put(&format!("/{version}/{name}"), *b);
                sourceforge.put(&format!("/{name}"), *b);
            }
            let release = json!({ "assets": assets }).to_string();
            api.put("/releases/latest", release.clone());
            api.put(&format!("/releases/tags/v{version}"), release);
            let places = Places {
                github: github.start().await,
                api: api.start().await,
                sourceforge: sourceforge.start().await,
                keys: vec![STANDARD.encode(key(9).public_key()), STANDARD.encode(key(1).public_key())],
                https: false,
                patience: Duration::from_millis(400),
            };
            Self { github, api, sourceforge, places }
        }
        fn asked(&self) -> [bool; 3] {
            [&self.github, &self.api, &self.sourceforge].map(|s| !s.asked().is_empty())
        }
    }

    #[test]
    fn a_newer_version_is_told_by_its_numbers() {
        assert!(newer("0.0.10", "0.0.9") && newer("1.0.0", "0.9.9"));
        for (a, b) in [("0.0.5", "0.0.5"), ("0.0.4", "0.0.5"), ("0.0.6-rc1", "0.0.5"), ("0.0", "0.0.5"), ("0.0.6.1", "0.0.5"), ("0.0.6", "?")] {
            assert!(!newer(a, b), "{a} {b}");
        }
    }

    #[test]
    fn the_real_places_and_key_are_in_order() {
        let p = Places::default();
        if cfg!(not(feature = "try-update")) {
            assert!(p.https && [&p.github, &p.api, &p.sourceforge].iter().all(|a| a.starts_with("https://")));
            assert!(p.keys.iter().all(|k| STANDARD.decode(k).unwrap().len() == 32));
        }
    }

    #[tokio::test]
    async fn asks_the_next_place_only_when_one_does_not_answer() {
        let mut w = World::new(NEW, &[]).await;
        let who = |w: &World, chosen: &'static str| {
            let p = w.places.clone();
            async move { p.newest(chosen).await.map(|(r, place)| (r.version, place)).map_err(|e| e.to_string()) }
        };
        for chosen in ["", "github", "something else"] {
            assert_eq!(who(&w, chosen).await, Ok((NEW.into(), Place::GitHub)));
            assert_eq!(w.asked(), [true, false, false]);
        }
        assert_eq!(who(&w, "sourceforge").await, Ok((NEW.into(), Place::SourceForge)));
        assert_eq!(w.asked(), [true, false, true]);

        w.places.github = silent().await;
        assert_eq!(who(&w, "").await, Ok((NEW.into(), Place::Api)));
        assert_eq!(w.asked(), [false, true, false]);
        w.places.api = "http://127.0.0.1:1".into(); // refused
        assert_eq!(who(&w, "").await, Ok((NEW.into(), Place::SourceForge)));
        // The one that was chosen is out of reach: the others help out.
        let there = std::mem::replace(&mut w.places.sourceforge, silent().await);
        assert_eq!(who(&w, "sourceforge").await, Err("SourceForge: no answer".into()));
        assert_eq!(who(&w, "").await, Err("GitHub: no answer".into()));
        (w.places.github, w.places.sourceforge) = (there, silent().await); // laid out differently: a 404 is no answer either
        assert_eq!(who(&w, "").await, Err("GitHub: it answered 404 Not Found".into()));
    }

    #[tokio::test]
    async fn a_copy_that_is_behind_hides_nothing() {
        let (file, old) = (b"new".to_vec(), World::new("98.0.0", &[]).await);
        let mut w = World::new(NEW, &[("console", "a.nro", &file)]).await;
        w.places.sourceforge = old.places.sourceforge.clone();
        let (r, place) = w.places.newest("sourceforge").await.unwrap();
        assert_eq!((&*r.version, place), (NEW, Place::GitHub));
        // SourceForge does not have its files yet either.
        let to = a_folder("behind").join("a.nro");
        w.places.fetch(&r, &r.files["console"], "sourceforge", &to, |_| {}).await.unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), file);
        std::fs::remove_dir_all(to.parent().unwrap()).unwrap();
        // The other way round, and with GitHub out of reach, SourceForge's word counts.
        (w.places.github, w.places.api) = ("http://127.0.0.1:1".into(), "http://127.0.0.1:1".into());
        assert_eq!(w.places.newest("sourceforge").await.unwrap().0.version, "98.0.0");
    }

    #[tokio::test]
    async fn believes_only_a_list_with_our_signature() {
        let w = World::new(NEW, &[]).await;
        let forged = json!({ "version": "99.9.9", "files": {} }).to_string();
        // Another list with the old signature, another key, a page that wants a login, nothing.
        w.github.put("/releases/latest/download/latest.json", forged.clone());
        assert_eq!(w.places.newest("").await.unwrap().1, Place::Api);
        for sig in [STANDARD.encode(key(2).sign(forged.as_bytes())), "<html>Log in".into(), String::new()] {
            w.github.put("/releases/latest/download/latest.json.sig", sig);
            assert_eq!(w.places.newest("").await.unwrap().1, Place::Api);
        }
        // Signed, but its names lead out of the folder.
        let odd = json!({ "version": "99.9.9", "files": { "macos": { "name": "../x", "sha256": "", "size": 1 } } }).to_string();
        w.github.put("/releases/latest/download/latest.json.sig", STANDARD.encode(key(1).sign(odd.as_bytes())));
        w.github.put("/releases/latest/download/latest.json", odd);
        assert_eq!(w.places.newest("").await.unwrap().1, Place::Api);
    }

    #[tokio::test]
    async fn a_file_must_be_the_one_in_the_list() {
        let good = vec![7u8; 100_000];
        let w = World::new(NEW, &[("console", "a.nro", &good)]).await;
        let (r, _) = w.places.newest("").await.unwrap();
        let (dir, f) = (a_folder("fetch"), r.files["console"].clone());
        let to = dir.join("a.nro");
        w.places.fetch(&r, &f, "", &to, |_| {}).await.unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), good);
        w.asked();
        // Too short, too long, another one of the same length: the next place has the right one.
        for bad in [&good[..5], &[&good[..], b"x"].concat(), &vec![8u8; 100_000]] {
            w.github.put(&format!("/releases/download/v{NEW}/a.nro"), bad);
            w.places.fetch(&r, &f, "", &to, |_| {}).await.unwrap();
            assert_eq!(std::fs::read(&to).unwrap(), good);
            assert_eq!(w.asked(), [true, true, false]);
        }
        w.api.put("/releases/assets/2", "x");
        w.sourceforge.put(&format!("/{NEW}/a.nro"), "x");
        let e = w.places.fetch(&r, &f, "", &to, |_| {}).await.unwrap_err().to_string();
        assert_eq!(e, "GitHub: a.nro did not arrive as it should be");
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Needs the internet: cargo test -p ns2-engine -- --ignored real_places
    #[tokio::test]
    #[ignore]
    async fn the_real_places_have_the_files() {
        let sha256 = "25549954c046e4eeef31476b04bb2c65ed93d11b57021fd62d91641799e690b4".into();
        let f = File { name: "ns2upload.nro".into(), sha256, size: 1_403_367 };
        let r = Release { version: "0.0.4".into(), files: HashMap::new() };
        let (p, dir) = (Places::default(), a_folder("real"));
        for place in order("") {
            let started = Instant::now();
            p.copy(&p.client().unwrap(), place, &r, &f, &dir.join("a"), true, &|_| {}).await.unwrap_or_else(|e| panic!("{place:?}: {e}"));
            println!("{place:?}: {:?}", started.elapsed());
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    fn tar_gz(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut t = tar::Builder::new(flate2::write::GzEncoder::new(vec![], flate2::Compression::fast()));
        for (name, b) in files {
            let mut h = tar::Header::new_gnu();
            h.set_size(b.len() as u64);
            h.set_mode(0o644);
            t.append_data(&mut h, name, *b).unwrap();
        }
        t.into_inner().unwrap().finish().unwrap()
    }
    fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut z = ::zip::ZipWriter::new(std::io::Cursor::new(vec![]));
        for (name, b) in files {
            z.start_file(*name, ::zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(b).unwrap();
        }
        z.finish().unwrap().into_inner()
    }

    #[test]
    fn takes_only_the_programs_out_of_a_download() {
        let files: [(&str, &[u8]); 3] = [("NS2Upload-1/ns2", b"tool"), ("NS2Upload-1/GUIDE.md", b"text"), ("NS2Upload-1/ns2upload", b"page")];
        for (name, b) in [("a.tar.gz", tar_gz(&files)), ("a.zip", zip(&files))] {
            let dir = a_folder(&format!("unpack-{name}"));
            std::fs::write(dir.join(name), b).unwrap();
            std::fs::create_dir(dir.join("new")).unwrap();
            unpack(&dir.join(name), &["ns2upload", "ns2"], &dir.join("new")).unwrap();
            assert_eq!(std::fs::read(dir.join("new/ns2upload")).unwrap(), b"page");
            assert_eq!(std::fs::read_dir(dir.join("new")).unwrap().count(), 2, "nothing else");
            let e = unpack(&dir.join(name), &["ns2upload.exe"], &dir.join("new")).unwrap_err().to_string();
            assert_eq!(e, "the download has no ns2upload.exe");
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn exchanges_two_files_or_leaves_them() {
        let d = a_folder("exchange");
        let [a, b, old] = ["now", "new", "old"].map(|n| d.join(n));
        std::fs::write(&a, "1").unwrap();
        assert!(exchange(&a, &b, &old).is_err());
        assert_eq!(std::fs::read(&a).unwrap(), b"1", "there is always one");
        std::fs::write(&b, "2").unwrap();
        exchange(&a, &b, &old).unwrap();
        assert_eq!((std::fs::read(&a).unwrap(), std::fs::read(&old).unwrap()), (b"2".to_vec(), b"1".to_vec()));
        std::fs::remove_dir_all(d).unwrap();
    }

    /// The whole way with programs that are scripts. The real ones: tools/try_update.sh.
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread")]
    async fn puts_a_new_version_in_place_or_changes_nothing() {
        let Some(system) = system() else { return };
        let says = |v: &str| format!("#!/bin/sh\necho ns2upload {v}\n").into_bytes();
        for (i, (new, trouble)) in [(says(NEW), None), (says("0.0.1"), Some("does not start here")), (b"\x7fELF".to_vec(), Some("does not start here"))]
            .into_iter()
            .enumerate()
        {
            let files: [(&str, &[u8]); 2] = [("d/ns2", b"new tool"), ("d/ns2upload", &new)];
            let (name, b) = if system == "macos" { ("a.zip", zip(&files)) } else { ("a.tar.gz", tar_gz(&files)) };
            let w = World::new(NEW, &[(system, name, &b)]).await;
            let dir = a_folder(&format!("whole-{i}"));
            // People call the program what they like.
            let (page, tool) = (dir.join("my ns2upload"), dir.join("ns2"));
            std::fs::write(&page, "old").unwrap();
            std::fs::write(&tool, "old tool").unwrap();
            let mut app = App::new(dir.join("state"), false).unwrap();
            {
                let a = Arc::get_mut(&mut app).unwrap();
                (a.program, a.places_for_updates) = (page.clone(), w.places.clone());
            }
            assert!(app.update().is_err(), "nobody has looked yet");
            app.look_for_update().await.unwrap();
            assert_eq!(app.news.lock().unwrap().newest.as_deref(), Some(NEW));
            let busy = app.last_job().unwrap(); // a backup runs
            app.update().unwrap();
            app.update().unwrap(); // a second click
            tokio::time::sleep(Duration::from_millis(1500)).await;
            assert_eq!(std::fs::read(&page).unwrap(), b"old", "it waits for the job");
            drop(busy);
            let read = |p: &Path| std::fs::read(p).unwrap();
            if let Some(trouble) = trouble {
                let error = loop {
                    if let Some(e) = app.news.lock().unwrap().error.clone() {
                        break e;
                    }
                    tokio::time::sleep(Duration::from_millis(50)).await;
                };
                assert!(error.starts_with("99.0.1 was not installed") && error.contains(trouble), "{error}");
                assert_eq!((read(&page), read(&tool)), (b"old".to_vec(), b"old tool".to_vec()));
                assert!(!app.again.load(Relaxed) && app.last_job().is_some(), "it goes on as before");
            } else {
                tokio::time::timeout(Duration::from_secs(20), app.quit.notified()).await.unwrap();
                assert!(app.again.load(Relaxed) && app.last_job().is_none(), "nothing starts any more");
                assert_eq!((read(&page), read(&tool)), (new, b"new tool".to_vec()));
            }
            clean(&page);
            for _ in 0..100 {
                if !dir.join(WORK).exists() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            assert!(!dir.join(WORK).exists(), "nothing is left lying about");
            std::fs::remove_dir_all(dir).unwrap();
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn brings_the_consoles_program_to_where_it_is() {
        let at = |f: &[&str]| folders(&f.iter().map(|f| (f.to_string(), 1)).collect::<Vec<_>>());
        assert_eq!(at(&["a.nro", "x/ns2upload.txt"]), ["/switch"]);
        assert_eq!(at(&["NS2Upload.nro", "ns2upload/ns2upload.nro"]), ["/switch", "/switch/ns2upload"]);

        let w = World::new(VERSION, &[(CONSOLE, "ns2upload.nro", b"new program")]).await;
        let bench = Bench::new("update-console").await;
        bench.put("switch/tools/ns2upload.nro", b"old program");
        let mut app = App::new(bench.client.state.clone(), false).unwrap();
        Arc::get_mut(&mut app).unwrap().places_for_updates = w.places.clone();
        app.settings.lock().unwrap().console = bench.client.addr.clone();
        assert!(app.update_console().is_ok());
        for _ in 0..200 {
            if !app.job.lock().unwrap().running {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        let j = app.job.lock().unwrap().clone();
        assert!(j.error.is_none() && j.result.contains("open it again"), "{:?} {}", j.error, j.result);
        assert_eq!(std::fs::read(bench.dir.join("sd/switch/tools/ns2upload.nro")).unwrap(), b"new program");
        assert!(!bench.dir.join("sd/switch/ns2upload.nro").exists(), "no second one");
    }
}
