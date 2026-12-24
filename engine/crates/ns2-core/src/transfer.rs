//! Files to and from the console, as they are.
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use ava1::gen;
use ava1::manifest::{self, Manifest};
use ava1::recv::{download_job, download_open, LocalSink, RecvOptions};
use ava1::send::{Progress, SendError};
use ava1::source::LocalSource;

use crate::client::{show, Client};
use crate::push::push;
use crate::{names, Res};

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
    // The console says whether it is a file: a file asked for as a folder is refused, so ask again.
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
        result = download_job(&mut s.job(ava1::keys::random_bytes()?), path, flags, sink, o).await;
        if !matches!(result, Err(SendError::Refused { .. })) {
            break;
        }
    }
    shown.abort();
    s.close().await;
    let r = result?;
    Ok(Sent { dest: to.display().to_string(), files: r.files, bytes: r.bytes, sent: r.bytes, twice: 0, seconds: started.elapsed().as_secs_f64() })
}


/// Every file in a folder of the console: its path and size.
pub async fn list(c: &Client, path: &str) -> Res<Vec<(String, u64)>> {
    let _console = c.hold().await?;
    let s = c.paired().await?;
    let mut job = s.job(ava1::keys::random_bytes()?);
    let m = download_open(&mut job, path, 0, 0).await?;
    let _ = job.control.send(&gen::JobCancel { job_id: job.job_id, reason: gen::ERR_CANCELLED }).await;
    s.close().await;
    Ok(m.entries.iter().filter(|e| e.kind == gen::ENTRY_FILE).map(|e| (e.path.clone(), e.size)).collect())
}
