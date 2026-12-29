//! What the engine knows and does: the settings, whether the console is there, and the one job at a time.
use std::collections::HashMap;
use std::future::Future;
use std::net::{Ipv4Addr, SocketAddrV4};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use ns2_core::client::{mode, Client, CodeWanted, Hold, Mode, Moved, Pairing, Say};
use ns2_core::{backup, find, names, restore, transfer, versions, Res};
use serde::{Deserialize, Serialize};
use tokio::sync::Notify;

use crate::autostart::Autostart;
use crate::update::{News, Places, Release};

#[derive(Serialize, Deserialize, Clone, Default, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// The console's address; empty: not set up yet.
    pub console: String,
    /// Where the versions go, on the computer the engine runs on.
    pub folder: String,
    /// Back up without being asked: see `due`.
    pub auto: bool,
    /// Do not look for new versions of NS2Upload.
    pub no_updates: bool,
    /// Who is asked for them first: "github", "sourceforge", or empty for automatic.
    pub update_from: String,
}
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Kept {
    settings: Settings,
    key: Option<String>,
    /// The public key of the console at that address: by it the same one is found again at another.
    #[serde(skip_serializing_if = "Option::is_none")]
    console_key: Option<String>,
    /// When a backup last ended well, in seconds since 1970, and in which folder.
    backed_up: u64,
    backed_up_to: String,
    /// What to leave out, chosen since the last backup. The backup then remembers it, for the next ones too.
    #[serde(skip_serializing_if = "Option::is_none")]
    without: Option<Vec<String>>,
    /// The entry that starts it with the computer was made for this state folder.
    autostart: bool,
}

#[derive(Serialize, Clone, Default)]
#[serde(tag = "state", rename_all = "lowercase")]
pub enum Console {
    #[default]
    Unset,
    Away {
        why: String,
    },
    /// It answers and does not know this computer, and nobody has allowed pairing there.
    Stranger,
    /// It shows a code on the TV, for `enter_code`.
    Code,
    Here {
        name: String,
        firmware: String,
        helper: String,
        /// Nothing is open there: the plugin answers, which cannot put anything back.
        background: bool,
    },
}

#[derive(Serialize, Clone, Default)]
pub struct Job {
    pub id: u64,
    pub kind: &'static str,
    /// What it is about: "/switch/app".
    pub about: String,
    pub running: bool,
    /// What it does right now.
    pub line: String,
    pub bytes: u64,
    pub total: u64,
    pub files: u64,
    pub files_total: u64,
    pub per_second: f64,
    /// Somebody has to press a button on the console.
    pub button: Option<Button>,
    /// A file from the console waits for the browser: its name.
    pub file: Option<String>,
    /// How it ended.
    pub result: String,
    pub error: Option<String>,
}
#[derive(Serialize, Clone)]
pub struct Button {
    pub written: usize,
    pub deleted: usize,
}

pub struct App {
    dir: PathBuf,
    pub key: Option<String>,
    pub phone: OnceLock<String>,
    pub settings: Mutex<Settings>,
    pub console: Mutex<Console>,
    pub job: Mutex<Job>,
    task: Mutex<Option<tokio::task::AbortHandle>>,
    keeping: Mutex<()>,
    /// The code the console shows. Another one is asked for after `CODE_LASTS`.
    code: Mutex<Option<(CodeWanted, Hold, Instant)>>,
    /// The settings changed, or the console was paired: look again.
    look: Notify,
    /// Files that arrive from browsers, until they are sent, and when the last one of each lot came.
    lots: Mutex<HashMap<u64, (Arc<Incoming>, Instant)>>,
    /// What the job of this number copied from the console, for the browser: once.
    ready: Mutex<Option<(u64, Incoming, PathBuf)>>,
    /// The folder of the card that was read last, when, and after which job: a job may have changed it.
    seen: Mutex<Option<(transfer::Tree, Instant, u64)>>,
    pub autostart: OnceLock<Autostart>,
    pub quit: Notify,
    /// One search of the network at a time.
    finding: tokio::sync::Mutex<()>,
    /// For tests: where to look instead of the home network.
    pub places: OnceLock<Vec<SocketAddrV4>>,
    /// This program's file. Asked for once: Linux gives another answer when it was replaced.
    pub program: PathBuf,
    pub news: Mutex<News>,
    pub release: Mutex<Option<Release>>,
    pub places_for_updates: Places,
    /// After `quit`: start the program that is there then.
    pub again: AtomicBool,
}

pub struct Busy;
/// A folder of its own for files on their way, which goes when nobody needs it any more.
pub struct Incoming(pub PathBuf);
impl Drop for Incoming {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
/// See `last_job`: when it is dropped, others may start again.
pub struct LastJob(Arc<App>, u64);
impl Drop for LastJob {
    fn drop(&mut self) {
        self.0.ended(self.1, Ok(String::new()));
    }
}
const CODE_LASTS: Duration = Duration::from_secs(60);
/// How long what was read of the card is shown without asking again.
const SEEN_LASTS: Duration = Duration::from_secs(5 * 60);
/// A page that was closed in the middle sends nothing more.
const LOT_LASTS: Duration = Duration::from_secs(60 * 60);

impl App {
    pub fn new(dir: PathBuf, lan: bool) -> Res<Arc<Self>> {
        std::fs::create_dir_all(&dir)?;
        let _ = std::fs::remove_dir_all(dir.join("incoming")); // files from the browser that never got further
        let mut kept: Kept = match std::fs::read(dir.join("engine.json")) {
            Ok(b) => serde_json::from_slice(&b).map_err(|e| format!("{}: {e}", dir.join("engine.json").display()))?,
            Err(_) => Kept { settings: Settings { auto: true, ..Default::default() }, ..Default::default() },
        };
        if lan && kept.key.is_none() {
            let mut b = [0u8; 16];
            getrandom::fill(&mut b).map_err(|e| e.to_string())?;
            kept.key = Some(b.iter().map(|b| format!("{b:02x}")).collect());
        }
        if kept.settings.folder.is_empty() {
            let home = std::env::var_os("NS2UPLOAD_BACKUPS").map(PathBuf::from);
            let home = home.or_else(|| std::env::home_dir().map(|h| h.join("NS2Upload backups")));
            kept.settings.folder = home.unwrap_or_default().display().to_string();
        }
        keep(&dir, &kept)?;
        Ok(Arc::new(Self {
            dir,
            key: kept.key.filter(|_| lan),
            phone: OnceLock::new(),
            settings: Mutex::new(kept.settings),
            console: Mutex::default(),
            job: Mutex::default(),
            task: Mutex::default(),
            keeping: Mutex::default(),
            code: Mutex::default(),
            look: Notify::new(),
            lots: Mutex::default(),
            ready: Mutex::default(),
            seen: Mutex::default(),
            autostart: OnceLock::new(),
            quit: Notify::new(),
            finding: Default::default(),
            places: OnceLock::new(),
            program: std::env::current_exe()?.canonicalize()?,
            news: Mutex::default(),
            release: Mutex::default(),
            places_for_updates: Places::default(),
            again: AtomicBool::new(false),
        }))
    }

    pub fn set(&self, s: Settings) -> Res<()> {
        let s = Settings { console: s.console.trim().into(), folder: s.folder.trim().into(), ..s };
        if !s.folder.is_empty() && !Path::new(&s.folder).is_absolute() {
            return Err("the folder's whole path is needed, like /home/me/backups".into());
        }
        let ok = |c: char| c.is_ascii_alphanumeric() || ".-:[]".contains(c);
        if !s.console.chars().all(ok) {
            return Err("the console's address looks like 192.168.1.20: NS2Upload shows it on the TV".into());
        }
        self.change(|k| {
            if k.settings.console != s.console {
                k.console_key = None; // perhaps another console
            }
            k.settings = s.clone();
        })?;
        *self.settings.lock().unwrap() = s;
        self.look.notify_one();
        Ok(())
    }

    fn kept(&self) -> Res<Kept> {
        Ok(serde_json::from_slice(&std::fs::read(self.dir.join("engine.json"))?)?)
    }
    fn change(&self, how: impl FnOnce(&mut Kept)) -> Res<()> {
        let _one = self.keeping.lock().unwrap();
        let mut kept = self.kept()?;
        how(&mut kept);
        keep(&self.dir, &kept)
    }

    async fn search(&self) -> Res<Vec<find::Found>> {
        let _one = self.finding.lock().await;
        let last = place(&self.settings.lock().unwrap().console).map(|p| *p.ip());
        find::look(self.places.get().cloned().unwrap_or_else(|| find::places(last))).await
    }
    /// The addresses at which a console answers.
    pub async fn find(&self) -> Res<Vec<String>> {
        Ok(self.search().await?.iter().map(find::Found::address).collect())
    }
    /// The console that was at `old` and is not any more: a router can give it another address. Only that one, by its key.
    async fn follow(&self, old: &str) -> Res<()> {
        let (Some(key), Some(_)) = (self.kept()?.console_key, place(old)) else { return Ok(()) };
        let found = self.search().await?;
        let Some(new) = found.iter().find(|f| hex(&f.key) == key).map(find::Found::address) else { return Ok(()) };
        let mut settings = self.settings.lock().unwrap();
        if settings.console == old && new != old {
            self.change(|k| k.settings.console = new.clone())?;
            settings.console = new;
        }
        Ok(())
    }
    fn remember(&self, console: &str, key: &[u8; 32]) -> Res<()> {
        let key = Some(hex(key));
        if self.kept()?.console_key == key {
            return Ok(());
        }
        self.change(|k| {
            if k.settings.console == console {
                k.console_key = key;
            }
        })
    }

    /// Where the versions are. On a drive that is not connected now they are not gone, and a new folder in its
    /// place would only begin again with everything.
    pub fn root(&self) -> Res<PathBuf> {
        let folder = self.settings.lock().unwrap().folder.clone();
        let root = PathBuf::from(&folder);
        if self.kept()?.backed_up_to == folder && !root.join(".lock").exists() {
            let how = "If it is on a drive, connect it. Otherwise choose another folder in the settings";
            return Err(format!("The folder with your backups is not there: {folder}. {how}").into());
        }
        Ok(root)
    }

    fn client(self: &Arc<Self>, job: Option<u64>) -> Res<Client> {
        let console = self.settings.lock().unwrap().console.clone();
        if console.is_empty() {
            return Err("set the console's address first".into());
        }
        let app = Arc::downgrade(self);
        let say = move |s: Say| {
            if let (Some(app), Some(id)) = (app.upgrade(), job) {
                app.said(id, s);
            }
        };
        Client::new(&console, self.dir.clone(), Arc::new(say))
    }

    fn said(&self, id: u64, s: Say) {
        let mut j = self.job.lock().unwrap();
        if j.id != id || !j.running {
            return;
        }
        match s {
            Say::Line(l) => (j.line, j.button) = (l, None),
            Say::Moved(m) => {
                let Moved { bytes, total, files, files_total, per_second } = m;
                (j.bytes, j.total, j.files, j.files_total, j.per_second) = (bytes, total, files, files_total, per_second);
            }
            Say::Button { written, deleted, .. } => {
                j.button = Some(Button { written, deleted });
                j.line = "Press X on the console".into();
            }
        }
    }

    /// Starts a job, unless one is running. Its future ends with a sentence for the person.
    pub fn start<F, W>(self: &Arc<Self>, kind: &'static str, about: String, work: W) -> Result<u64, Busy>
    where
        F: Future<Output = Res<String>> + Send + 'static,
        W: FnOnce(Client) -> F + Send + 'static,
    {
        let id = {
            let mut j = self.job.lock().unwrap();
            if j.running {
                return Err(Busy);
            }
            *j = Job { id: j.id + 1, kind, about, running: true, line: "Connecting to the console".into(), ..Default::default() };
            j.id
        };
        let app = self.clone();
        let task = tokio::spawn(async move {
            let r = match app.client(Some(id)) {
                Ok(c) => work(c).await,
                Err(e) => Err(e),
            };
            app.ended(id, r.map_err(|e| e.to_string()));
        });
        *self.task.lock().unwrap() = Some(task.abort_handle());
        Ok(id)
    }

    fn ended(&self, id: u64, r: Result<String, String>) {
        let mut j = self.job.lock().unwrap();
        if j.id == id && j.running {
            (j.running, j.button, j.line) = (false, None, String::new());
            match r {
                Ok(s) => j.result = s,
                Err(e) => j.error = Some(e),
            }
        }
    }

    /// Stops the job. Not a restore: what the console has begun it finishes, and only it can say how it ended.
    pub fn stop(&self) -> Res<()> {
        let id = {
            let j = self.job.lock().unwrap();
            if !j.running {
                return Ok(());
            }
            if j.kind == "restore" {
                return Err("press B on the console to stop it".into());
            }
            j.id
        };
        if let Some(t) = self.task.lock().unwrap().take() {
            t.abort();
        }
        let kind = self.job.lock().unwrap().kind;
        self.ended(id, Err(if kind == "backup" { "Stopped. The next one goes on from here" } else { "Stopped" }.into()));
        Ok(())
    }

    /// `unasked`: nobody pressed a button for it.
    pub fn backup(self: &Arc<Self>, unasked: bool) -> Result<u64, Busy> {
        let (root, app) = (self.root(), self.clone());
        self.start("backup", String::new(), move |c| async move {
            let root = root?;
            let without = app.kept()?.without;
            let o = if unasked { backup::backup_unasked(&c, &root, without.clone()).await? } else { backup::backup(&c, &root, without.clone()).await? };
            app.change(|k| {
                (k.backed_up, k.backed_up_to) = (now(), root.display().to_string());
                // The backup knows it now, unless somebody chose again meanwhile.
                k.without.take_if(|w| Some(&*w) == without.as_ref());
            })?;
            if !o.problems.is_empty() {
                return Err(format!("Not everything could be copied. {}", o.problems.join(". ")).into());
            }
            Ok(match o.made {
                Some(_) => "Backed up".into(),
                None => "Nothing has changed since the last backup".into(),
            })
        })
    }

    /// `what` is a path inside the version: setup/switch/app.
    pub fn restore(self: &Arc<Self>, version: &str, what: &str) -> Res<Result<u64, Busy>> {
        let plain = |p: &str| Path::new(p).components().all(|c| matches!(c, std::path::Component::Normal(_)));
        if version.is_empty() || version.contains(['/', '\\']) || !plain(version) || !plain(what) {
            return Err("that is not in a backup".into());
        }
        if matches!(*self.console.lock().unwrap(), Console::Here { background: true, .. }) {
            return Err("open NS2Upload on the console first: putting something back needs a button there".into());
        }
        let path = self.root()?.join(version).join(what);
        Ok(self.start("restore", format!("/{}", what.trim_start_matches("setup/")), move |c| async move {
            let r = restore::restore(&c, &path).await?;
            Ok(if r.written + r.deleted == 0 {
                format!("{} is already as it was in that version", r.what)
            } else {
                format!("{} is back as it was. What was there before is in the backup {}", r.what, r.before)
            })
        }))
    }

    /// Sends files and folders that are on this computer. `ours`: they are in there, and go with it however this ends.
    pub fn send(self: &Arc<Self>, what: Vec<PathBuf>, to: String, ours: Option<Arc<Incoming>>) -> Result<u64, Busy> {
        let name = |p: &PathBuf| p.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let about = names::some(&what.iter().map(name).collect::<Vec<_>>());
        self.start("send", about, move |c| async move {
            let _ours = ours;
            let (mut there, mut warnings) = (vec![], vec![]);
            for src in &what {
                let r = transfer::send(&c, src, &to).await.map_err(|e| {
                    let before = if there.is_empty() { String::new() } else { format!(". Already there: {}", names::some(&there)) };
                    format!("{} was not sent to {to}: {e}{before}", name(src))
                })?;
                warnings.extend(r.warning());
                there.push(r.dest);
            }
            let are = if there.len() == 1 { "is" } else { "are" };
            Ok([vec![format!("{} {are} on the console", names::some(&there))], warnings].concat().join(". "))
        })
    }

    pub fn incoming(&self) -> Res<(u64, Incoming)> {
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let i = Incoming(self.dir.join("incoming").join(n.to_string()));
        std::fs::create_dir_all(&i.0)?;
        Ok((n, i))
    }
    /// Where files from a browser wait until they are sent to the console together.
    pub fn new_lot(&self) -> Res<u64> {
        let (n, i) = self.incoming()?;
        let mut lots = self.lots.lock().unwrap();
        lots.retain(|_, (_, last)| last.elapsed() < LOT_LASTS);
        lots.insert(n, (Arc::new(i), Instant::now()));
        Ok(n)
    }
    pub fn lot(&self, n: u64) -> Option<Arc<Incoming>> {
        let mut lots = self.lots.lock().unwrap();
        let (lot, last) = lots.get_mut(&n)?;
        *last = Instant::now();
        Some(lot.clone())
    }
    pub fn drop_lot(&self, n: u64) {
        self.lots.lock().unwrap().remove(&n);
    }
    pub fn send_lot(self: &Arc<Self>, n: u64, to: String) -> Res<Result<u64, Busy>> {
        let lot = self.lot(n).ok_or("those files are not here any more: send them again")?;
        let mut what = std::fs::read_dir(&lot.0)?.map(|e| Ok(e?.path())).collect::<std::io::Result<Vec<_>>>()?;
        what.sort();
        if what.is_empty() {
            return Err("there is nothing to send".into());
        }
        let r = self.send(what, to, Some(lot));
        if r.is_ok() {
            self.drop_lot(n);
        }
        Ok(r)
    }

    /// Copies something from the console into a folder of this computer.
    pub fn save(self: &Arc<Self>, path: String, to: PathBuf) -> Result<u64, Busy> {
        self.start("get", path.clone(), move |c| async move {
            let r = transfer::get(&c, &path, &to).await?;
            Ok([vec![format!("It is in {}", r.dest)], r.warning().into_iter().collect()].concat().join(". "))
        })
    }
    /// The same for the browser, which takes it with `take_ready`: a folder becomes a .zip.
    pub fn get(self: &Arc<Self>, path: String) -> Res<Result<u64, Busy>> {
        let app = self.clone();
        Ok(self.start("get", path.clone(), move |c| async move {
            app.ready.lock().unwrap().take(); // nobody came for it
            let (_, dir) = app.incoming()?;
            let r = transfer::get(&c, &path, &dir.0).await?;
            let mut file = PathBuf::from(&r.dest);
            if file.is_dir() {
                c.say.as_ref()(Say::Line("Making one file of it".into()));
                let zip = dir.0.join(format!("{}.zip", file.file_name().unwrap_or_default().to_string_lossy()));
                file = tokio::task::spawn_blocking(move || crate::zip::pack(&file, &zip).and_then(|()| std::fs::remove_dir_all(&file)).map(|()| zip)).await??;
            }
            let name = file.file_name().unwrap_or_default().to_string_lossy().into_owned();
            {
                let mut j = app.job.lock().unwrap();
                j.file = Some(name.clone());
                *app.ready.lock().unwrap() = Some((j.id, dir, file));
            }
            Ok([vec![format!("{name} is copied")], r.warning().into_iter().collect()].concat().join(". "))
        }))
    }
    pub fn take_ready(&self, job: u64) -> Option<(Incoming, PathBuf)> {
        self.ready.lock().unwrap().take_if(|(id, ..)| *id == job).map(|(_, dir, file)| (dir, file))
    }

    /// What is left out at the top of the card from the next backup on.
    pub fn without(&self) -> Res<Vec<String>> {
        if let Some(chosen) = self.kept()?.without {
            return Ok(chosen);
        }
        let root = self.root()?;
        Ok(if root.is_dir() { versions::all(&root)?.pop().map(|v| v.without).unwrap_or_default() } else { vec![] })
    }
    pub fn leave_out(&self, name: &str, out: bool) -> Res<()> {
        if name.is_empty() || name.contains('/') {
            return Err("only what is at the top of the SD card can be left out".into());
        }
        let mut all = self.without()?;
        all.retain(|n| !n.eq_ignore_ascii_case(name));
        if out {
            all.push(name.into());
        }
        self.change(|k| k.without = Some(all))
    }

    pub fn start_with_computer(&self, on: bool) -> Res<()> {
        self.autostart.get().ok_or("NS2Upload cannot do that on this system")?.set(on)?;
        self.change(|k| k.autostart = on)
    }
    /// The program may be in another folder than when the entry was made.
    pub fn renew_autostart(&self) {
        if let (Some(a), Ok(Kept { autostart: true, .. })) = (self.autostart.get(), self.kept()) {
            if a.is_on() {
                let _ = a.set(true);
            }
        }
    }
    /// Takes the place of a job, so that no other starts any more. None while one runs.
    pub fn last_job(self: &Arc<Self>) -> Option<LastJob> {
        let mut j = self.job.lock().unwrap();
        if j.running {
            return None;
        }
        *j = Job { id: j.id + 1, kind: "update", running: true, ..Default::default() };
        Some(LastJob(self.clone(), j.id))
    }

    pub fn end(&self) -> Res<()> {
        let j = self.job.lock().unwrap();
        if j.running && j.kind == "restore" {
            return Err("not while something is put back: press B on the console to stop that".into());
        }
        self.quit.notify_one();
        Ok(())
    }

    pub async fn list(self: &Arc<Self>, path: &str) -> Res<Vec<(String, u64)>> {
        if self.job.lock().unwrap().running {
            return Err("something else is running: see status".into());
        }
        transfer::list(&self.client(None)?, path).await
    }

    pub async fn look_at(self: &Arc<Self>, path: &str) -> Res<Vec<transfer::Found>> {
        if self.job.lock().unwrap().running {
            return Err("Wait until the console is ready with the other job".into());
        }
        if path.trim_matches('/').is_empty() {
            self.seen.lock().unwrap().take();
            return transfer::top(&self.client(None)?).await;
        }
        let job = self.job.lock().unwrap().id;
        if let Some((tree, when, at)) = &*self.seen.lock().unwrap() {
            // Not for the folder that was asked for then: somebody who closes and opens it wants to see it anew.
            let deeper = when.elapsed() < SEEN_LASTS && *at == job && !tree.is(path);
            if let Some(found) = deeper.then(|| tree.look(path)).flatten() {
                return Ok(found);
            }
        }
        let tree = transfer::tree(&self.client(None)?, path).await?;
        let found = tree.look(path).unwrap_or_default();
        *self.seen.lock().unwrap() = Some((tree, Instant::now(), job));
        Ok(found)
    }

    pub async fn enter_code(&self, code: &str) -> Res<()> {
        let (wanted, _hold, _) = self.code.lock().unwrap().take().ok_or("that code is no longer shown: use the one on the TV now")?;
        let r = wanted.enter(code).await;
        self.look.notify_one();
        r
    }

    /// For tests and MCP: until the job `id` has ended, or `at_most` has passed.
    pub async fn wait(&self, id: u64, at_most: Duration) -> Job {
        let end = tokio::time::Instant::now() + at_most;
        loop {
            let j = self.job.lock().unwrap().clone();
            if j.id != id || !j.running || j.button.is_some() || tokio::time::Instant::now() > end {
                return j;
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    }
}

fn hex(key: &[u8; 32]) -> String {
    key.iter().map(|b| format!("{b:02x}")).collect()
}
/// An address in numbers. A name stays what it is: whoever gave it to the console keeps it right.
fn place(console: &str) -> Option<SocketAddrV4> {
    let alone = || console.parse::<Ipv4Addr>().ok().map(|ip| SocketAddrV4::new(ip, ns2_core::client::PORT));
    console.parse().ok().or_else(alone)
}

pub fn now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs()
}

/// Whether to back up a console that is there all the time, because the plugin answers. Best is the moment a game
/// was closed: it has saved, and nobody is playing. `came`: it was not there at the last look; `since`: the last backup.
pub(crate) fn due(game_before: u64, game: u64, came: bool, since: Duration) -> bool {
    const MINUTE: u64 = 60;
    let longer = |minutes: u64| since > Duration::from_secs(minutes * MINUTE);
    match (game_before, game) {
        (0, 0) => longer(if came { 10 } else { 6 * 60 }),
        (_, 0) => true,
        _ => longer(24 * 60), // some leave a game open for days
    }
}
/// A look at the console while it is there, and the time between two backups that did not go well.
const LOOK: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 20 });
const AGAIN: Duration = Duration::from_secs(15 * 60);
/// Between two searches for a console that is away. Mostly it is only asleep.
const SEARCH: Duration = Duration::from_secs(10 * 60);

fn keep(dir: &Path, k: &Kept) -> Res<()> {
    let (path, tmp) = (dir.join("engine.json"), dir.join("engine.json.new"));
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600); // the key is in it
    std::io::Write::write_all(&mut o.open(&tmp)?, &serde_json::to_vec_pretty(k)?)?;
    std::fs::rename(tmp, path)?;
    Ok(())
}

/// Knows whether the console is there, and backs it up: the program each time it is opened, the plugin when it is `due`.
pub async fn watch(app: Arc<App>) {
    let set = |c: Console| *app.console.lock().unwrap() = c;
    let mut here = String::new(); // the console that was there at the last look
    let (mut game, mut tried) = (0, None::<Instant>); // of a console with the plugin
    let mut was = Mode::default();
    let mut away = None::<Option<Instant>>; // since the last look; and when it was searched for
    loop {
        app.code.lock().unwrap().take_if(|(.., since)| since.elapsed() > CODE_LASTS);
        let settings = app.settings.lock().unwrap().clone();
        let Ok(c) = app.client(None) else {
            here.clear();
            set(Console::Unset);
            app.look.notified().await;
            continue;
        };
        // Somebody works with it, here or in another program: then it is there, and must be left alone.
        let Ok(Some(hold)) = c.try_hold() else {
            tokio::time::sleep(Duration::from_millis(500)).await;
            continue;
        };
        let session = match c.pair().await {
            Ok(Pairing::Known(s)) => match (c.info(&s).await, mode(&s).await) {
                (Ok(i), Ok(m)) => {
                    let _ = app.remember(&settings.console, &s.peer_key());
                    away = None;
                    set(Console::Here { name: i.name, firmware: i.firmware, helper: i.helper, background: m.background });
                    Some((s, m))
                }
                _ => None, // gone while we asked: the next look says so
            },
            Ok(Pairing::Code(wanted)) => {
                here.clear();
                *app.code.lock().unwrap() = Some((wanted, hold, Instant::now()));
                set(Console::Code);
                tokio::select! {
                    () = tokio::time::sleep(CODE_LASTS) => {}
                    () = app.look.notified() => {}
                }
                continue;
            }
            Err(e) => {
                here.clear();
                let why = e.to_string();
                set(if why.contains("pairing") { Console::Stranger } else { Console::Away { why } });
                None
            }
        };
        drop(hold);
        let Some((s, mut m)) = session else {
            // Not at the first look: it may only be changing between the program and the plugin.
            if away.is_some_and(|searched| searched.is_none_or(|t| t.elapsed() > SEARCH)) {
                away = Some(Some(Instant::now()));
                tokio::select! {
                    _ = app.follow(&settings.console) => {}
                    () = app.look.notified() => {}
                }
                if app.settings.lock().unwrap().console != settings.console {
                    continue;
                }
            }
            away.get_or_insert(None);
            tokio::select! {
                () = tokio::time::sleep(Duration::from_secs(4)) => {}
                () = app.look.notified() => {}
            }
            continue;
        };
        let auto = settings.auto && !settings.folder.is_empty();
        // The program was opened, also when the plugin answered until then.
        let mut came = here != settings.console;
        let opened = !m.background && (came || was.background);
        (here, was) = (settings.console, m);
        if auto && opened {
            let _ = app.backup(true);
        }
        // Open for as long as nobody else needs the console: its end says that the console went away.
        loop {
            if m.background {
                let since = Duration::from_secs(now().saturating_sub(app.kept().map_or(0, |k| k.backed_up)));
                let closed = game != 0 && m.game == 0;
                let wanted = due(game, m.game, came, since) && (closed || tried.is_none_or(|t| t.elapsed() > AGAIN));
                (game, came) = (m.game, false);
                if auto && wanted {
                    tried = Some(Instant::now());
                    let _ = app.backup(true);
                }
            }
            tokio::select! {
                _ = s.closed() => break,
                () = app.look.notified() => break,
                () = tokio::time::sleep(LOOK), if m.background => match mode(&s).await {
                    Ok(now) => m = now,
                    Err(_) => break,
                }
            }
        }
    }
}
