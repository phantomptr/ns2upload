//! The connection to the helper on the console.
use std::io::BufRead;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ava1::keys::Identity;
use ava1::peers::PeerStore;
use ava1::send::Progress;
use ava1::session::{connect, Session, Timing};
use ava1::wire::Message;

use crate::Res;

const PORT: u16 = 9140;
/// How long to wait for a console that went away, with nothing arriving meanwhile.
pub const AWAY: Duration = Duration::from_secs(120);

pub struct Client {
    pub addr: String,
    pub state: PathBuf,
    pub me: Arc<Identity>,
    pub peers: Arc<Mutex<PeerStore>>,
}

impl Client {
    pub fn new(console: &str, state: PathBuf) -> Res<Self> {
        std::fs::create_dir_all(&state)?;
        Ok(Self {
            addr: if console.contains(':') { console.into() } else { format!("{console}:{PORT}") },
            me: Arc::new(Identity::load_or_create(&state.join("identity"))?),
            peers: Arc::new(Mutex::new(PeerStore::load(&state.join("peers"))?)),
            state,
        })
    }

    pub async fn session(&self) -> Result<Session, ava1::Ava1Error> {
        connect(&self.addr, self.me.clone(), self.peers.clone(), "ns2", Timing::default()).await
    }

    /// A session the console has accepted; asks for the code on the TV when it has not yet.
    pub async fn paired(&self) -> Res<Session> {
        let mut s = self.session().await?;
        if !s.pairing_pending() {
            return Ok(s);
        }
        if !s.needs_user_pairing() {
            return Err("this console says it knows this computer, but this computer does not know the console: \
                        another device may be answering at that address"
                .into());
        }
        eprintln!("The Switch 2 shows a code. Type it here:");
        let line = tokio::task::spawn_blocking(|| {
            let mut l = String::new();
            std::io::stdin().lock().read_line(&mut l).map(|_| l)
        })
        .await??;
        s.confirm_pairing(line.trim().parse().map_err(|_| "the code is a six-digit number")?).await?;
        eprintln!("Paired.");
        Ok(s)
    }
}

/// Why a call to the helper brought no answer.
#[derive(Debug)]
pub enum CallError {
    /// The connection ended.
    Away(String),
    /// The helper said no: an AVA1 status and its reason.
    Refused(u16, String),
}

impl From<CallError> for Box<dyn std::error::Error> {
    fn from(e: CallError) -> Self {
        match e {
            CallError::Away(m) | CallError::Refused(_, m) => m.into(),
        }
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
        st => Err(CallError::Refused(st, String::from_utf8_lossy(&r.body).into_owned())),
    }
}

pub fn read<M: Message>(body: &[u8]) -> Result<M, CallError> {
    M::decode(body).map_err(|e| CallError::Refused(ava1::gen::ERR_PROTOCOL, format!("the helper's answer is not valid: {e}")))
}

pub fn mib(b: u64) -> f64 {
    b as f64 / 1048576.0
}

/// What a job counts and does not send, because it is here already or left out.
#[derive(Default)]
pub struct Skipped {
    pub files: AtomicU64,
    pub bytes: AtomicU64,
}

/// A line each second in which something arrived, for as long as the returned task lives.
pub fn show(p: &Arc<Progress>, skipped: Arc<Skipped>) -> tokio::task::JoinHandle<()> {
    let p = p.clone();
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
            eprintln!(
                "  {:.0} of {:.0} MiB, {} of {} files, {:.1} MiB/s",
                mib(now),
                mib(bytes(&p.bytes_total)),
                files(&p.files_durable),
                files(&p.files_total),
                mib(now.saturating_sub(last)) / t.elapsed().as_secs_f64(),
            );
            (last, t) = (now, Instant::now());
        }
    })
}
