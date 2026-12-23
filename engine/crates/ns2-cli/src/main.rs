//! `ns2`: talks to NS2Upload's helper on a Switch 2.
mod names;

use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ava1::gen;
use ava1::keys::Identity;
use ava1::manifest::{self, Manifest};
use ava1::peers::PeerStore;
use ava1::recv::{download_job, LocalSink, RecvOptions};
use ava1::send::{send_job, Progress, SendError, SendOptions};
use ava1::session::{connect, Session, Timing};
use ava1::source::LocalSource;

const PORT: u16 = 9140;
/// How long an upload waits for a console that went away, with nothing landing meanwhile.
const AWAY: Duration = Duration::from_secs(120);
const USAGE: &str = "usage: ns2 [--state <folder>] <console address> <command>

  info                    what answers there (pairs first when the console does not know this computer)
  send <file|folder> <folder on the SD card>
                          copies it there; run it again to go on with an upload that stopped
  get <path on the SD card> <folder>
                          copies a file or folder from the console

Paths on the SD card start with /, like /switch.";

type Res<T> = Result<T, Box<dyn std::error::Error>>;

struct Client {
    addr: String,
    state: PathBuf,
    me: Arc<Identity>,
    peers: Arc<Mutex<PeerStore>>,
}

impl Client {
    fn new(console: &str, state: PathBuf) -> Res<Self> {
        std::fs::create_dir_all(&state)?;
        Ok(Self {
            addr: if console.contains(':') { console.into() } else { format!("{console}:{PORT}") },
            me: Arc::new(Identity::load_or_create(&state.join("identity"))?),
            peers: Arc::new(Mutex::new(PeerStore::load(&state.join("peers"))?)),
            state,
        })
    }

    async fn session(&self) -> Result<Session, ava1::Ava1Error> {
        connect(&self.addr, self.me.clone(), self.peers.clone(), "ns2", Timing::default()).await
    }

    /// A session the console has accepted; asks for the code on the TV when it has not yet.
    async fn paired(&self) -> Res<Session> {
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

/// The same source and destination always make the same job, so sending again goes on where it stopped.
fn job_id(peer: &[u8; 32], src: &Path, dest: &str) -> [u8; 16] {
    let mut h = blake3::Hasher::new();
    for part in [&peer[..], src.as_os_str().as_encoded_bytes(), dest.as_bytes()] {
        h.update(&(part.len() as u64).to_le_bytes()).update(part);
    }
    h.finalize().as_bytes()[..16].try_into().unwrap()
}

fn mib(b: u64) -> f64 {
    b as f64 / 1048576.0
}

fn show(p: &Arc<Progress>) -> tokio::task::JoinHandle<()> {
    let p = p.clone();
    tokio::spawn(async move {
        let (mut last, mut t) = (p.bytes_durable.load(Relaxed), Instant::now());
        loop {
            tokio::time::sleep(Duration::from_secs(1)).await;
            let now = p.bytes_durable.load(Relaxed);
            eprintln!(
                "  {:.0} of {:.0} MiB, {} of {} files, {:.1} MiB/s, {} lanes",
                mib(now),
                mib(p.bytes_total.load(Relaxed)),
                p.files_durable.load(Relaxed),
                p.files_total.load(Relaxed),
                mib(now.saturating_sub(last)) / t.elapsed().as_secs_f64(),
                p.lanes.load(Relaxed),
            );
            (last, t) = (now, Instant::now());
        }
    })
}

async fn send(c: &Client, src: &str, folder: &str) -> Res<()> {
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
    let source = Arc::new(source);

    let mut session = Some(c.paired().await?);
    let id = job_id(&session.as_ref().unwrap().peer_key(), &src, &dest);
    let progress = Arc::new(Progress::default());
    let started = Instant::now();
    let shown = show(&progress);
    let (mut best, mut moved) = (0, Instant::now());
    let result = loop {
        let why = match session.take() {
            Some(s) => {
                let mut o = SendOptions::upload(&dest);
                o.progress = progress.clone();
                o.persist = Some(c.state.join("send").join(ava1::hex::encode(&id)));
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
                    Err(SendError::Refused { status: gen::ERR_BUSY, message }) => message,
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
        eprintln!("  waiting for the console: {why}");
        tokio::time::sleep(Duration::from_secs(1)).await;
    };
    shown.abort();
    let done = result?;
    let s = started.elapsed().as_secs_f64();
    // What this run moved, not the job's size: a resumed job's earlier part cost no time now.
    let sent = progress.bytes_sent.load(Relaxed);
    println!(
        "{dest}: {} files, {:.1} MiB in all. This run sent {:.1} MiB in {s:.1} s ({:.1} MiB/s), {:.1} MiB of it twice, up to {} lanes",
        done.files,
        mib(done.bytes),
        mib(sent),
        mib(sent) / s,
        mib(done.resent),
        done.max_lanes
    );
    Ok(())
}

async fn get(c: &Client, path: &str, folder: &str) -> Res<()> {
    let name = path.trim_end_matches('/').rsplit('/').next().filter(|n| !n.is_empty()).ok_or("name a file or folder")?;
    let to = Path::new(folder).join(name);
    if to.exists() {
        return Err(format!("{} is there already", to.display()).into());
    }
    std::fs::create_dir_all(folder)?;
    let s = c.paired().await?;
    let progress = Arc::new(Progress::default());
    let started = Instant::now();
    let shown = show(&progress);
    let jobs_dir = c.state.join("receive");
    std::fs::create_dir_all(&jobs_dir)?;
    // The console says whether it is a file: a file asked for as a folder is refused, so ask again.
    let mut last = None;
    for (single, flags) in [(true, gen::JF_SINGLE_FILE), (false, 0)] {
        let r = download_job(
            &mut s.job(ava1::keys::random_bytes()?),
            path,
            flags,
            Arc::new(LocalSink::new(to.clone(), single)),
            RecvOptions {
                credit: 32 << 20,
                flags,
                jobs_dir: jobs_dir.clone(),
                ordered: false,
                progress: progress.clone(),
                cancel: Arc::default(),
                progress_deadline: None,
            },
        )
        .await;
        match r {
            Err(e @ SendError::Refused { .. }) if single => last = Some(e),
            r => {
                last = r.as_ref().err().map(|e| SendError::Protocol(e.to_string()));
                if let Ok(d) = r {
                    let t = started.elapsed().as_secs_f64();
                    println!("{}: {} files, {:.1} MiB in {t:.1} s ({:.1} MiB/s)", to.display(), d.files, mib(d.bytes), mib(d.bytes) / t);
                }
                break;
            }
        }
    }
    shown.abort();
    s.close().await;
    last.map_or(Ok(()), |e| Err(e.into()))
}

async fn run() -> Res<()> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let state = if args.first().is_some_and(|a| a == "--state") && args.len() > 1 {
        args.remove(0);
        PathBuf::from(args.remove(0))
    } else {
        PathBuf::from(std::env::var_os("HOME").ok_or("HOME is not set: use --state")?).join(".ns2upload")
    };
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args[..] {
        [console, "info"] => {
            let s = Client::new(console, state)?.paired().await?;
            let i = s.node_info().await?;
            println!("{} ({}), system {}, helper {}", i.name, i.platform, i.firmware.unwrap_or_default(), i.version);
            s.close().await;
            Ok(())
        }
        [console, "send", src, folder] => send(&Client::new(console, state)?, src, folder).await,
        [console, "get", path, folder] => get(&Client::new(console, state)?, path, folder).await,
        _ => Err(USAGE.into()),
    }
}

#[tokio::main]
async fn main() {
    if let Err(e) = run().await {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
