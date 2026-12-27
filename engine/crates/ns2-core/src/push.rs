//! An upload that waits for a console that went away and goes on where it stopped.
use std::sync::atomic::Ordering::Relaxed;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ava1::gen;
use ava1::manifest::Manifest;
use ava1::send::{send_job, Progress, SendError, SendOptions, SendReport};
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

pub(crate) async fn push(c: &Client, source: Arc<LocalSource>, files: Arc<Manifest>, dest: &str, id: [u8; 16], single: bool) -> Res<Pushed> {
    let progress = Arc::new(Progress::default());
    let persist = c.state.join("send").join(ava1::hex::encode(&id));
    let started = Instant::now();
    let shown = show(c, &progress, Arc::default());
    let (mut session, mut best, mut moved) = (None, 0, Instant::now());
    let result = loop {
        let why = match session.take() {
            Some(s) => {
                let s: ava1::session::Session = s;
                let mut o = SendOptions::upload(dest);
                o.progress = progress.clone();
                o.persist = Some(persist.clone());
                if single {
                    o.flags |= gen::JF_SINGLE_FILE;
                }
                let r = send_job(&mut s.job(id), files.clone(), source.clone(), o).await;
                s.close().await;
                match r {
                    Ok(done) if done.status == gen::STATUS_OK => break Ok(done),
                    Ok(done) => break Err(format!("the console ended it ({}): {}", done.status, done.message.unwrap_or_default())),
                    Err(SendError::Disconnected(why)) => why,
                    Err(e @ SendError::OpenTimeout(_)) => e.to_string(),
                    // Another upload's unfinished files are there. That one does not end by itself: no use asking again.
                    Err(SendError::Refused { status: gen::ERR_BUSY, message }) if message.starts_with(UNFINISHED) => {
                        break Err(format!(
                            "another upload to {dest} has not finished. Start that one again to go on with it, or delete \
                             {dest}.ava-part on the SD card and try again"
                        ))
                    }
                    Err(SendError::Refused { status: status @ gen::ERR_BUSY, message }) => reason(status, message),
                    Err(SendError::Refused { status, message }) => break Err(reason(status, message)),
                    Err(e) => break Err(e.to_string()),
                }
            }
            None => match c.session().await {
                Ok(s) if s.pairing_pending() => break Err("the console no longer knows this computer".into()),
                Ok(s) => {
                    session = Some(s);
                    continue;
                }
                Err(e) => e.to_string(),
            },
        };
        let durable = progress.bytes_durable.load(Relaxed);
        if durable > best {
            (best, moved) = (durable, Instant::now());
        }
        if moved.elapsed() > AWAY {
            break Err(format!("the console did not come back: {why}. Run the same command to go on"));
        }
        c.line(format!("Waiting for the console: {why}"));
        tokio::time::sleep(Duration::from_secs(1)).await;
    };
    shown.abort();
    let mixed = std::mem::take(&mut *progress.changed_files.lock().unwrap()).into_iter().collect();
    Ok(Pushed { mixed, done: result?, sent: progress.bytes_sent.load(Relaxed), seconds: started.elapsed().as_secs_f64() })
}
