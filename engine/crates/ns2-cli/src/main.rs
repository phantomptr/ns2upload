//! `ns2`: talks to NS2Upload's helper on a Switch 2.
mod backup;
mod client;
mod names;
#[rustfmt::skip]
#[allow(dead_code)]
mod ns2_gen;
mod versions;

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ava1::gen;
use ava1::manifest::{self, Manifest};
use ava1::recv::{download_job, download_open, LocalSink, RecvOptions};
use ava1::send::{send_job, Progress, SendError, SendOptions};
use ava1::source::LocalSource;

use client::{mib, show, Client, AWAY};
use versions::{changes, Change, How, Version};

const USAGE: &str = "usage: ns2 [--state <folder>] <console address> <command>

  info                    what answers there (pairs first when the console does not know this computer)
  send <file|folder> <folder on the SD card>
                          copies it there; run it again to go on with an upload that stopped
  get <path on the SD card> <folder>
                          copies a file or folder from the console
  list <folder on the SD card>
                          every file in it, with its size
  backup <folder> [--without <name>]...
                          copies all saves and the SD card's homebrew into the folder, as a new version;
                          older versions stay, and only what changed is sent and takes space.
                          Copies of games are left out, and so is each <name> at the top of the card
                          (remembered for the next time; --without \"\" forgets them)

ns2 history <folder> [<version>]
                          the versions in a backup folder, or everything that changed in one

Paths on the SD card start with /, like /switch.";

type Res<T> = Result<T, Box<dyn std::error::Error>>;

/// The same source and destination always make the same job, so sending again goes on where it stopped.
fn job_id(peer: &[u8; 32], src: &Path, dest: &str) -> [u8; 16] {
    let mut h = blake3::Hasher::new();
    for part in [&peer[..], src.as_os_str().as_encoded_bytes(), dest.as_bytes()] {
        h.update(&(part.len() as u64).to_le_bytes()).update(part);
    }
    h.finalize().as_bytes()[..16].try_into().unwrap()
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
    let shown = show(&progress, Arc::default());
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
    let shown = show(&progress, Arc::default());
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

async fn list(c: &Client, path: &str) -> Res<()> {
    let s = c.paired().await?;
    let mut job = s.job(ava1::keys::random_bytes()?);
    let m = download_open(&mut job, path, 0, 0).await?;
    let _ = job.control.send(&gen::JobCancel { job_id: job.job_id, reason: gen::ERR_CANCELLED }).await;
    s.close().await;
    for e in m.entries.iter().filter(|e| e.kind == gen::ENTRY_FILE) {
        println!("{:>12}  {}", e.size, e.path);
    }
    println!("{} files, {:.1} MiB", m.files(), mib(m.bytes()));
    Ok(())
}

/// "2 new, 5 changed" for each thing that changed.
fn print_changes(all: &[Change]) {
    let mut items: Vec<&Change> = vec![];
    for c in all {
        if !items.iter().any(|i| i.id == c.id) {
            items.push(c);
        }
    }
    for i in items {
        let of = |how| all.iter().filter(|c| c.id == i.id && c.how == how).count();
        let mut parts = vec![];
        match (&i.path, i.how) {
            (None, How::New) => parts.push("new".to_string()),
            (None, _) => parts.push("no longer on the console".into()),
            _ => {
                for (how, word) in [(How::New, "new"), (How::Changed, "changed"), (How::Gone, "gone")] {
                    if of(how) > 0 {
                        parts.push(format!("{} {word}", of(how)));
                    }
                }
            }
        }
        println!("  {}: {}", i.item, parts.join(", "));
    }
}

async fn make_backup(c: &Client, folder: &str, without: &[&str]) -> Res<()> {
    let mut names = vec![];
    for pair in without.chunks(2) {
        match pair {
            ["--without", name] => names.push(name.trim_matches('/').to_string()),
            _ => return Err(USAGE.into()),
        }
    }
    let names = (!names.is_empty()).then(|| names.into_iter().filter(|n| !n.is_empty()).collect());
    let o = backup::backup(c, Path::new(folder), names).await?;
    match (&o.made, &o.last) {
        (Some(v), _) => println!("Backed up: {}", Path::new(folder).join(v).display()),
        (None, last) => println!("Nothing changed since {}", last.as_deref().unwrap_or_default()),
    }
    print_changes(&o.changes);
    if o.left_out.0 > 0 {
        println!("Left out: {} big files, {:.1} GiB (copies of games, and anything over 256 MiB)", o.left_out.0, mib(o.left_out.1) / 1024.0);
    }
    for (save, n) in &o.too_deep {
        println!("Left out: {n} in {save}, nested too deep for the console to open");
    }
    if o.problems.is_empty() {
        return Ok(());
    }
    Err(format!("Not everything could be copied:\n  {}", o.problems.join("\n  ")).into())
}

fn history(folder: &str, version: Option<&str>) -> Res<()> {
    let all = backup::history(Path::new(folder))?;
    let at = |i: usize| (i.checked_sub(1).map(|p| &all[p]), &all[i]);
    if let Some(name) = version {
        let i = all.iter().position(|v| v.name == name).ok_or_else(|| format!("there is no version {name:?}"))?;
        let (old, new) = at(i);
        for c in changes(old, new) {
            let how = match c.how {
                How::New => "new",
                How::Changed => "changed",
                How::Gone => "gone",
            };
            println!("{how:>8}  {}{}", c.item, c.path.map(|p| format!(": {p}")).unwrap_or_default());
        }
        return Ok(());
    }
    for i in 0..all.len() {
        let (old, new): (Option<&Version>, _) = at(i);
        let bytes: u64 = new.items.iter().map(|i| i.bytes()).sum();
        let saves = new.items.iter().filter(|i| i.id.starts_with("save:")).count();
        println!("{}  {saves} saves, {:.1} MiB in all, system {}", new.name, mib(bytes), new.firmware);
        for i in new.items.iter().filter(|i| i.old_because.is_some()) {
            println!("  {}: an older copy ({})", i.name, i.old_because.as_deref().unwrap_or_default());
        }
        if old.is_some() {
            print_changes(&changes(old, new));
        }
    }
    Ok(())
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
        ["history", folder] => history(folder, None),
        ["history", folder, version] => history(folder, Some(version)),
        [console, "list", path] => list(&Client::new(console, state)?, path).await,
        [console, "backup", folder, ref without @ ..] => make_backup(&Client::new(console, state)?, folder, without).await,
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
