//! Copying that waits for a console that went away and goes on where it stopped; and an upload that does.
use std::sync::atomic::Ordering::Relaxed;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ava1::gen;
use ava1::manifest::Manifest;
use ava1::send::{send_job, Progress, SendError, SendOptions, SendReport};
use ava1::session::Session;
use ava1::source::LocalSource;

use crate::client::{reason, show, Client, AWAY};
use crate::Res;

/// How AVA1 on the console (1.0.31 and later) begins to say it.
pub(crate) const UNFINISHED: &str = "an unfinished upload still has files there";

pub struct Pushed {
    pub done: SendReport,
    /// What this run moved, not the job's size: a resumed job's earlier part cost no time now.
    pub sent: u64,
    pub seconds: f64,
    /// Written to while they were read: what arrived may be part old, part new.
    pub mixed: Vec<String>,
}

/// Why one attempt over one connection did not do it.
pub(crate) enum Stop {
    /// The console went away, or is busy with something that ends: worth another attempt.
    Away(String),
    No(String),
}

/// The connections for one thing that is attempted until it is done, for as long as something still arrives now and then.
pub(crate) struct Tries<'a> {
    c: &'a Client,
    progress: Arc<Progress>,
    first: Option<Session>,
    /// How far it was, and when it last got further.
    best: u64,
    moved: Instant,
}
impl<'a> Tries<'a> {
    pub fn new(c: &'a Client, progress: Arc<Progress>, first: Option<Session>) -> Self {
        Self { c, progress, first, best: 0, moved: Instant::now() }
    }
    /// A connection for the next attempt, however long the console is away.
    pub async fn session(&mut self) -> Res<Session> {
        loop {
            if let Some(s) = self.first.take() {
                return Ok(s);
            }
            match self.c.session().await {
                Ok(s) if s.pairing_pending() => return Err("the console no longer knows this computer".into()),
                Ok(s) => return Ok(s),
                Err(e) => self.wait(e.to_string()).await?,
            }
        }
    }
    /// What an attempt came to. None: another one, after a moment.
    pub async fn ended<T>(&mut self, r: Result<T, Stop>) -> Res<Option<T>> {
        match r {
            Ok(done) => Ok(Some(done)),
            Err(Stop::Away(why)) => self.wait(why).await.map(|()| None),
            Err(Stop::No(why)) => Err(why.into()),
        }
    }
    async fn wait(&mut self, why: String) -> Res<()> {
        let durable = self.progress.bytes_durable.load(Relaxed);
        if durable > self.best {
            (self.best, self.moved) = (durable, Instant::now());
        }
        if self.moved.elapsed() > AWAY {
            return Err(format!("the console did not come back: {why}. Run the same command to go on").into());
        }
        self.c.line(format!("Waiting for the console: {why}"));
        tokio::time::sleep(Duration::from_secs(1)).await;
        Ok(())
    }
}

pub(crate) async fn push(c: &Client, source: Arc<LocalSource>, files: Arc<Manifest>, dest: &str, id: [u8; 16], single: bool) -> Res<Pushed> {
    let progress = Arc::new(Progress::default());
    let persist = c.state.join("send").join(ava1::hex::encode(&id));
    let started = Instant::now();
    let shown = show(c, &progress, Arc::default());
    let mut tries = Tries::new(c, progress.clone(), None);
    let attempts = async {
        loop {
            let s = tries.session().await?;
            let mut o = SendOptions::upload(dest);
            o.progress = progress.clone();
            o.persist = Some(persist.clone());
            if single {
                o.flags |= gen::JF_SINGLE_FILE;
            }
            let r = match send_job(&mut s.job(id), files.clone(), source.clone(), o).await {
                Ok(done) if done.status == gen::STATUS_OK => Ok(done),
                Ok(done) => Err(Stop::No(format!("the console ended it ({}): {}", done.status, done.message.unwrap_or_default()))),
                Err(SendError::Disconnected(why)) => Err(Stop::Away(why)),
                Err(e @ SendError::OpenTimeout(_)) => Err(Stop::Away(e.to_string())),
                // Another upload's unfinished files are there. That one does not end by itself: no use asking again.
                Err(SendError::Refused { status: gen::ERR_BUSY, message }) if message.starts_with(UNFINISHED) => Err(Stop::No(format!(
                    "another upload to {dest} has not finished. Start that one again to go on with it, or delete \
                     {dest}.ava-part on the SD card and try again"
                ))),
                Err(SendError::Refused { status: status @ gen::ERR_BUSY, message }) => Err(Stop::Away(reason(status, message))),
                Err(SendError::Refused { status, message }) => Err(Stop::No(reason(status, message))),
                Err(e) => Err(Stop::No(e.to_string())),
            };
            s.close().await;
            if let Some(done) = tries.ended(r).await? {
                return Res::Ok(done);
            }
        }
    };
    let result = attempts.await;
    shown.abort();
    let mixed = std::mem::take(&mut *progress.changed_files.lock().unwrap()).into_iter().collect();
    Ok(Pushed { mixed, done: result?, sent: progress.bytes_sent.load(Relaxed), seconds: started.elapsed().as_secs_f64() })
}
