//! Files to and from the console, as they are.
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ava1::gen;
use ava1::manifest::{self, Manifest};
use ava1::recv::{self, LocalSink, RecvOptions};
use ava1::router::JobLink;
use ava1::send::{Progress, SendError};
use ava1::session::Session;
use ava1::source::LocalSource;

use crate::client::{reason, show, Client};
use crate::push::push;
use crate::{names, Res};

/// How long to wait for a console that is busy: with a download of the same id that was cut off (AVA1 1.0.24 first
/// reads the whole folder for it), or, in the background, without memory until others have ended.
const BUSY: Duration = Duration::from_secs(if cfg!(test) { 2 } else { 60 });

/// Opens a download, and asks again while the console is busy.
pub(crate) async fn open_download(s: &Session, id: [u8; 16], src: &str, flags: u32, credit: u64) -> Result<(JobLink, Arc<Manifest>), SendError> {
    let started = Instant::now();
    loop {
        let mut job = s.job(id);
        match recv::download_open(&mut job, src, flags, credit).await {
            Err(SendError::Refused { status: gen::ERR_BUSY, .. }) if started.elapsed() < BUSY => {}
            r => return r.map(|m| (job, m)),
        }
        drop(job);
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

pub struct Sent {
    pub dest: String,
    pub files: u32,
    pub bytes: u64,
    /// What this run moved: less than `bytes` when it went on or updated.
    pub sent: u64,
    pub twice: u64,
    pub seconds: f64,
}

/// The same source and destination always make the same job, so sending again goes on where it stopped.
fn job_id(peer: &[u8; 32], src: &Path, dest: &str) -> [u8; 16] {
    let mut h = blake3::Hasher::new();
    for part in [&peer[..], src.as_os_str().as_encoded_bytes(), dest.as_bytes()] {
        h.update(&(part.len() as u64).to_le_bytes()).update(part);
    }
    h.finalize().as_bytes()[..16].try_into().unwrap()
}

/// Copies a file or folder into `folder` on the console. The same call again goes on, or updates it.
pub async fn send(c: &Client, src: &Path, folder: &str) -> Res<Sent> {
    let src = std::fs::canonicalize(src)?;
    let name = src.file_name().and_then(|n| n.to_str()).ok_or("the name to send is not valid text")?;
    let dest = format!("{}/{name}", folder.trim_end_matches('/'));
    if !dest.starts_with('/') {
        return Err("the folder on the SD card starts with /, like /switch".into());
    }
    let single = src.is_file();
    // A single file is read from its folder, under its own name.
    let source = LocalSource::new(if single { src.parent().ok_or("the file has no folder")?.into() } else { src.clone() });
    let files: Arc<Manifest> =
        Arc::new(if single { manifest::single(&source, name)? } else { manifest::walk(&source, &|_: &str| false)? });
    if let Some(why) = std::iter::once(dest.trim_start_matches('/'))
        .chain(files.entries.iter().map(|e| e.path.as_str()))
        .find_map(names::refused)
    {
        return Err(why.into());
    }
    if let Some((a, b)) = names::clash(files.entries.iter().map(|e| e.path.as_str())) {
        return Err(format!("{a:?} and {b:?} would be one file on the SD card, which ignores upper and lower case").into());
    }
    let _console = c.hold().await?;
    let id = job_id(&c.paired().await?.peer_key(), &src, &dest);
    let p = push(c, Arc::new(source), files, &dest, id, single).await?;
    Ok(Sent { dest, files: p.done.files, bytes: p.done.bytes, sent: p.sent, twice: p.done.resent, seconds: p.seconds })
}

/// Copies a file or folder from the console into `folder`.
pub async fn get(c: &Client, path: &str, folder: &Path) -> Res<Sent> {
    let name = path.trim_end_matches('/').rsplit('/').next().filter(|n| !n.is_empty()).ok_or("name a file or folder")?;
    let to = folder.join(name);
    if to.exists() {
        return Err(format!("{} is there already", to.display()).into());
    }
    std::fs::create_dir_all(folder)?;
    let _console = c.hold().await?;
    let s = c.paired().await?;
    let progress = Arc::new(Progress::default());
    let started = Instant::now();
    let shown = show(c, &progress, Arc::default());
    let jobs_dir = c.state.join("receive");
    std::fs::create_dir_all(&jobs_dir)?;
    // Most are files. A folder asked for as a file is refused as such: then ask for the folder.
    let mut result = Err(SendError::Cancelled);
    for (single, flags) in [(true, gen::JF_SINGLE_FILE), (false, 0)] {
        let o = RecvOptions {
            credit: 32 << 20,
            flags,
            jobs_dir: jobs_dir.clone(),
            ordered: false,
            progress: progress.clone(),
            cancel: Arc::default(),
            progress_deadline: None,
        };
        let sink = Arc::new(LocalSink::new(to.clone(), single));
        result = match open_download(&s, ava1::keys::random_bytes()?, path, flags, o.credit).await {
            Ok((mut job, m)) => recv::download_run(&mut job, m, None, sink, o).await,
            Err(e) => Err(e),
        };
        if !matches!(result, Err(SendError::Refused { status: gen::ERR_PROTOCOL, .. })) {
            break;
        }
    }
    shown.abort();
    s.close().await;
    let r = result.map_err(|e| match e {
        SendError::Refused { status, message } => reason(status, message),
        e => e.to_string(),
    })?;
    Ok(Sent { dest: to.display().to_string(), files: r.files, bytes: r.bytes, sent: r.bytes, twice: 0, seconds: started.elapsed().as_secs_f64() })
}


/// Every file in a folder of the console: its path and size.
pub async fn list(c: &Client, path: &str) -> Res<Vec<(String, u64)>> {
    let _console = c.hold().await?;
    let s = c.paired().await?;
    let (job, m) = open_download(&s, ava1::keys::random_bytes()?, path, 0, 0).await?;
    let _ = job.control.send(&gen::JobCancel { job_id: job.job_id, reason: gen::ERR_CANCELLED }).await;
    s.close().await;
    Ok(m.entries.iter().filter(|e| e.kind == gen::ENTRY_FILE).map(|e| (e.path.clone(), e.size)).collect())
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::Ordering::SeqCst;

    use super::*;
    use crate::stand_in::Bench;

    #[tokio::test(flavor = "multi_thread")]
    async fn gets_a_file_or_a_folder_also_from_a_busy_console() {
        let b = Bench::new("get").await;
        b.put("switch/app/a.nro", b"program");
        let to = b.dir.join("here");
        assert_eq!(get(&b.client, "/switch/app", &to).await.unwrap().files, 1);
        assert_eq!(std::fs::read(to.join("app/a.nro")).unwrap(), b"program");
        b.console.busy.store(1, SeqCst);
        get(&b.client, "/switch/app/a.nro", &to).await.unwrap();
        assert_eq!(std::fs::read(to.join("a.nro")).unwrap(), b"program");

        b.console.busy.store(u64::MAX, SeqCst);
        let why = get(&b.client, "/switch/app/a.nro", &to.join("2")).await.err().unwrap().to_string();
        assert!(why.contains("busy"), "{why}");
        assert!(!to.join("2/a.nro").exists());
    }
}
