//! The connection to the helper on the console.
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ava1::keys::Identity;
use ava1::peers::PeerStore;
use ava1::send::Progress;
use ava1::session::{connect, Session, Timing};
use ava1::wire::Message;
use ava1::Ava1Error;

use crate::Res;

pub const PORT: u16 = 9140;
/// How long to wait for a console that went away, with nothing arriving meanwhile.
pub const AWAY: Duration = Duration::from_secs(120);

pub struct Client {
    pub addr: String,
    pub state: PathBuf,
    pub me: Arc<Identity>,
    pub peers: Arc<Mutex<PeerStore>>,
    pub say: Listener,
}

impl Client {
    pub fn new(console: &str, state: PathBuf, say: Listener) -> Res<Self> {
        std::fs::create_dir_all(&state)?;
        Ok(Self {
            addr: if console.contains(':') { console.into() } else { format!("{console}:{PORT}") },
            me: Arc::new(Identity::load_or_create(&state.join("identity"))?),
            peers: Arc::new(Mutex::new(PeerStore::load(&state.join("peers"))?)),
            state,
            say,
        })
    }

    pub async fn session(&self) -> Result<Session, Ava1Error> {
        connect(&self.addr, self.me.clone(), self.peers.clone(), this_computer(), Timing::default()).await
    }

    /// A session the console has accepted. `NotPaired` when it does not know this computer: see `pair`.
    pub async fn paired(&self) -> Res<Session> {
        match self.pair().await? {
            Pairing::Known(s) => Ok(s),
            Pairing::Code(_) => Err(NotPaired.into()),
        }
    }

    pub async fn pair(&self) -> Res<Pairing> {
        let s = self.session().await.map_err(|e| match e {
            Ava1Error::Io(_) | Ava1Error::Timeout | Ava1Error::Closed => {
                format!("The console does not answer at {}. Open NS2Upload on it and compare the address on the TV", self.addr)
            }
            e => e.to_string(),
        })?;
        if !s.pairing_pending() {
            return Ok(Pairing::Known(s));
        }
        if !s.needs_user_pairing() {
            return Err("this console says it knows this computer, but this computer does not know the console: \
                        another device may be answering at that address"
                .into());
        }
        Ok(Pairing::Code(CodeWanted(s)))
    }

    pub async fn info(&self, s: &Session) -> Res<Info> {
        let i = s.node_info().await?;
        Ok(Info { name: i.name, platform: i.platform, firmware: i.firmware.unwrap_or_default(), helper: i.version })
    }

    /// The console keeps one connection for each computer: a new one ends the one before. So whoever works with
    /// it holds this, in whatever program, and the others wait. Free again when it is dropped.
    pub async fn hold(&self) -> Res<Hold> {
        let mut told = false;
        loop {
            if let Some(h) = self.try_hold()? {
                return Ok(h);
            }
            if !std::mem::replace(&mut told, true) {
                self.line("Waiting for another NS2Upload on this computer to finish");
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
    }
    pub fn try_hold(&self) -> Res<Option<Hold>> {
        let f = std::fs::File::create(self.state.join("console.lock"))?;
        Ok(f.try_lock().is_ok().then_some(Hold { _file: f }))
    }

    pub(crate) fn line(&self, text: impl Into<String>) {
        (self.say)(Say::Line(text.into()));
    }
}

/// This computer's name, for the TV: several computers may ask to pair.
pub(crate) fn this_computer() -> &'static str {
    static NAME: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    NAME.get_or_init(|| {
        let asked = || std::process::Command::new("hostname").output().ok().and_then(|o| String::from_utf8(o.stdout).ok());
        let name = std::env::var("COMPUTERNAME").ok().or_else(|| std::fs::read_to_string("/proc/sys/kernel/hostname").ok()).or_else(asked);
        let short: String = name.iter().flat_map(|n| n.trim().split('.').next()).flat_map(|n| n.chars().take(40)).collect();
        if short.is_empty() { "NS2Upload".into() } else { short }
    })
}

pub struct Hold {
    _file: std::fs::File,
}

pub struct Info {
    pub name: String,
    pub platform: String,
    pub firmware: String,
    pub helper: String,
}

pub enum Pairing {
    /// It knows this computer.
    Known(Session),
    /// The console shows a code on the TV.
    Code(CodeWanted),
}
pub struct CodeWanted(Session);
impl CodeWanted {
    pub async fn enter(mut self, code: &str) -> Res<()> {
        let digits: String = code.chars().filter(|c| !c.is_whitespace()).collect();
        self.0.confirm_pairing(digits.parse().map_err(|_| "the code is a six-digit number")?).await?;
        self.0.close().await;
        Ok(())
    }
}

#[derive(Debug)]
pub struct NotPaired;
impl std::fmt::Display for NotPaired {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("this computer is not paired with the console yet")
    }
}
impl std::error::Error for NotPaired {}

/// What long work tells whoever started it.
#[derive(Debug, Clone)]
pub enum Say {
    Line(String),
    Moved(Moved),
    /// Somebody has to press a button on the console now.
    Button { what: String, version: String, written: usize, deleted: usize },
}
#[derive(Debug, Clone, Copy, Default)]
pub struct Moved {
    pub bytes: u64,
    pub total: u64,
    pub files: u64,
    pub files_total: u64,
    pub per_second: f64,
}
pub type Listener = Arc<dyn Fn(Say) + Send + Sync>;

/// Why a call to the helper brought no answer.
#[derive(Debug)]
pub enum CallError {
    /// The connection ended.
    Away(String),
    /// The helper said no: an AVA1 status and its reason.
    Refused(u16, String),
}

impl std::fmt::Display for CallError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            CallError::Away(m) | CallError::Refused(_, m) => f.write_str(m),
        }
    }
}
impl std::error::Error for CallError {}

/// The console's reason for a no. AVA1 gives none in a few cases, like a job of the same id that it is still ending.
pub(crate) fn reason(status: u16, message: String) -> String {
    match status {
        _ if !message.is_empty() => message,
        ava1::gen::ERR_BUSY => "the console is busy".into(),
        _ => format!("the console gave no reason (error {status})"),
    }
}

/// One of the helper's own calls (schema/ns2.toml).
pub async fn call(s: &Session, method: u16, body: &[u8]) -> Result<Vec<u8>, CallError> {
    let r = s.rpc(method, body).await.map_err(|e| CallError::Away(e.to_string()))?;
    match r.status {
        ava1::gen::STATUS_OK => Ok(r.body),
        ava1::gen::ERR_UNKNOWN_METHOD => {
            Err(CallError::Refused(r.status, "the helper on the console is too old for this: install the current one".into()))
        }
        st => Err(CallError::Refused(st, reason(st, String::from_utf8_lossy(&r.body).into_owned()))),
    }
}

pub fn read<M: Message>(body: &[u8]) -> Result<M, CallError> {
    M::decode(body).map_err(|e| CallError::Refused(ava1::gen::ERR_PROTOCOL, format!("the helper's answer is not valid: {e}")))
}

/// Which helper answers.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Mode {
    /// The plugin, with nothing open on the console: it has no screen, so no pairing and no putting back.
    pub background: bool,
    /// The game that is open; only the plugin knows it.
    pub game: u64,
}
pub async fn mode(s: &Session) -> Result<Mode, CallError> {
    match call(s, crate::ns2_gen::METHOD_HELPER_MODE, &[]).await {
        Ok(b) => read::<crate::ns2_gen::HelperMode>(&b).map(|m| Mode { background: m.background == 1, game: m.game }),
        Err(CallError::Refused(ava1::gen::ERR_UNKNOWN_METHOD, _)) => Ok(Mode::default()),
        Err(e) => Err(e),
    }
}

/// What a job counts and does not send, because it is here already or left out.
#[derive(Default)]
pub struct Skipped {
    pub files: AtomicU64,
    pub bytes: AtomicU64,
}

/// Tells each second in which something arrived, for as long as the returned task lives.
pub(crate) fn show(c: &Client, p: &Arc<Progress>, skipped: Arc<Skipped>) -> tokio::task::JoinHandle<()> {
    let (p, say) = (p.clone(), c.say.clone());
    tokio::spawn(async move {
        let bytes = |n: &AtomicU64| n.load(Relaxed).saturating_sub(skipped.bytes.load(Relaxed));
        let files = |n: &AtomicU64| n.load(Relaxed).saturating_sub(skipped.files.load(Relaxed));
        let (mut last, mut t) = (bytes(&p.bytes_durable), Instant::now());
        loop {
            tokio::time::sleep(Duration::from_secs(1)).await;
            let now = bytes(&p.bytes_durable);
            if now == last {
                t = Instant::now();
                continue;
            }
            say(Say::Moved(Moved {
                bytes: now,
                total: bytes(&p.bytes_total),
                files: files(&p.files_durable),
                files_total: files(&p.files_total),
                per_second: now.saturating_sub(last) as f64 / t.elapsed().as_secs_f64(),
            }));
            (last, t) = (now, Instant::now());
        }
    })
}
