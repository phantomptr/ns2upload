//! What the engine knows and does: the settings, whether the console is there, and the one job at a time.
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use ns2_core::client::{mode, Client, CodeWanted, Hold, Mode, Moved, Pairing, Say};
use ns2_core::{backup, restore, transfer, Res};
use serde::{Deserialize, Serialize};
use tokio::sync::Notify;

#[derive(Serialize, Deserialize, Clone, Default, PartialEq)]
#[serde(default)]
pub struct Settings {
    /// The console's address; empty: not set up yet.
    pub console: String,
    /// Where the versions go, on the computer the engine runs on.
    pub folder: String,
    /// Back up without being asked: see `due`.
    pub auto: bool,
}
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct Kept {
    settings: Settings,
    key: Option<String>,
    /// When a backup last ended well, in seconds since 1970, and in which folder.
    backed_up: u64,
    backed_up_to: String,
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
}

pub struct Busy;
/// A folder of its own for one file, which goes when nobody needs it any more.
pub struct Incoming(pub PathBuf);
impl Drop for Incoming {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
const CODE_LASTS: Duration = Duration::from_secs(60);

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
        self.change(|k| k.settings = s.clone())?;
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
    fn start<F, W>(self: &Arc<Self>, kind: &'static str, about: String, work: W) -> Result<u64, Busy>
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
            let o = if unasked { backup::backup_unasked(&c, &root).await? } else { backup::backup(&c, &root, None).await? };
            app.change(|k| (k.backed_up, k.backed_up_to) = (now(), root.display().to_string()))?;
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

    /// Sends a file that is on this computer. `ours`: it is in there, and goes with it however this ends.
    pub fn send(self: &Arc<Self>, src: PathBuf, to: String, ours: Option<Incoming>) -> Result<u64, Busy> {
        let name = src.file_name().unwrap_or_default().to_string_lossy().into_owned();
        self.start("send", name.clone(), move |c| async move {
            let _ours = ours;
            let r = transfer::send(&c, &src, &to).await.map_err(|e| format!("{name} was not sent to {to}: {e}"))?;
            Ok(match r.warning() {
                Some(w) => format!("{} is on the console. {w}", r.dest),
                None => format!("{} is on the console", r.dest),
            })
        })
    }

    /// Where a file from the browser waits until it is on the console.
    pub fn incoming(&self) -> Res<Incoming> {
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let i = Incoming(self.dir.join("incoming").join(n.to_string()));
        std::fs::create_dir_all(&i.0)?;
        Ok(i)
    }

    pub async fn list(self: &Arc<Self>, path: &str) -> Res<Vec<(String, u64)>> {
        if self.job.lock().unwrap().running {
            return Err("something else is running: see status".into());
        }
        transfer::list(&self.client(None)?, path).await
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

fn now() -> u64 {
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
