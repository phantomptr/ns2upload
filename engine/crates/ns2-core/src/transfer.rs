//! Files to and from the console, as they are.
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ava1::gen;
use ava1::journal::job_dir;
use ava1::manifest::{self, Manifest};
use ava1::recv::{self, LocalSink, RecvOptions};
use ava1::router::JobLink;
use ava1::send::{Progress, SendError};
use ava1::session::Session;
use ava1::source::LocalSource;

use crate::backup::{part, resumed};
use crate::client::{call, read, reason, show, Client};
use crate::ns2_gen::{CardList, METHOD_CARD_LIST};
use crate::push::{push, Stop, Tries};
use crate::{names, Res};

const CREDIT: u64 = 32 << 20;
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

/// Before this run opens a download for the first time. `note` is a file that is there while one is running, with its id: if
/// it is there now, an earlier run died in the middle. To the console that looks like a connection that broke, and for some
/// seconds it would go on with its list of the folder from then, without what has changed since. So that one is called off.
/// Once in a run: after a break of its own, going on with that list is right.
pub(crate) async fn begin(s: &Session, id: [u8; 16], src: &str, flags: u32, note: &Path) -> Result<(), SendError> {
    let hex = ava1::hex::encode(&id);
    if std::fs::read_to_string(note).is_ok_and(|n| n == hex) {
        let (job, _) = open_download(s, id, src, flags, 0).await?;
        cancel(job).await;
    }
    std::fs::create_dir_all(note.parent().unwrap_or(Path::new(".")))?;
    Ok(std::fs::write(note, hex)?)
}

/// A file that a program on the console has open for writing. The console lets nobody else read it, or even look
/// at it, so the helper lists it without any permission; every other file has some.
pub(crate) fn in_use(e: &ava1::manifest::Entry) -> bool {
    e.kind == gen::ENTRY_FILE && e.mode & 0o7777 == 0
}

/// Whether the console has something to download there.
async fn opens(s: &Session, path: &str) -> Result<bool, SendError> {
    match open_download(s, ava1::keys::random_bytes()?, path, 0, 0).await {
        Ok((job, _)) => {
            cancel(job).await;
            Ok(true)
        }
        Err(SendError::Refused { status: gen::ERR_PATH, .. }) => Ok(false),
        Err(e) => Err(e),
    }
}
pub(crate) async fn cancel(job: JobLink) {
    let _ = job.control.send(&gen::JobCancel { job_id: job.job_id, reason: gen::ERR_CANCELLED }).await;
}

pub struct Sent {
    pub dest: String,
    pub files: u32,
    pub bytes: u64,
    /// What this run moved: less than `bytes` when it went on or updated.
    pub sent: u64,
    pub twice: u64,
    pub seconds: f64,
    /// Written to while they were read: the copies may be part old, part new.
    pub mixed: Vec<String>,
}

impl Sent {
    /// What to tell the person about files that changed on the way.
    pub fn warning(&self) -> Option<String> {
        let names = names::some(&self.mixed);
        (!self.mixed.is_empty()).then(|| format!("These files changed while they were copied and may be part old, part new. Copy them again: {names}"))
    }
}

/// The same source and destination always make the same job, so sending again goes on where it stopped. Two computers
/// can have the same paths.
fn job_id(me: &[u8; 32], peer: &[u8; 32], src: &Path, dest: &str) -> [u8; 16] {
    let mut h = blake3::Hasher::new();
    for part in [&me[..], &peer[..], src.as_os_str().as_encoded_bytes(), dest.as_bytes()] {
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
    let id = job_id(&c.me.public(), &c.paired().await?.peer_key(), &src, &dest);
    let p = push(c, Arc::new(source), files, &dest, id, single).await?;
    Ok(Sent { dest, files: p.done.files, bytes: p.done.bytes, sent: p.sent, twice: p.done.resent, seconds: p.seconds, mixed: p.mixed })
}

/// How long what an interrupted download noted is kept, for the same one to go on.
const NOTES: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// Removes what downloads noted that nobody went on with. Versions before 0.0.6 left something for every download.
fn tidy(jobs: &Path) {
    let old = |e: &std::fs::DirEntry| e.metadata()?.modified()?.elapsed().map_err(std::io::Error::other);
    for job in std::fs::read_dir(jobs).into_iter().flatten().flatten() {
        if old(&job).is_ok_and(|age| age > NOTES) {
            let _ = std::fs::remove_dir_all(job.path()).or_else(|_| std::fs::remove_file(job.path()));
        }
    }
}

/// Copies a file or folder from the console into `folder`. The same call again goes on where it stopped.
pub async fn get(c: &Client, path: &str, folder: &Path) -> Res<Sent> {
    let path = path.trim_end_matches('/');
    let name = path.rsplit('/').next().filter(|n| !n.is_empty()).ok_or("name a file or folder")?;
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
    tidy(&jobs_dir);
    // The same id for the same files and the same place: by it both sides know what is there already.
    let mut h = blake3::Hasher::new();
    let place = std::path::absolute(&to)?;
    for part in [b"get", &c.me.public()[..], &s.peer_key()[..], path.as_bytes(), place.as_os_str().as_encoded_bytes()] {
        h.update(&(part.len() as u64).to_le_bytes()).update(part);
    }
    let id: [u8; 16] = h.finalize().as_bytes()[..16].try_into().unwrap();
    let note = jobs_dir.join(format!("{}.running", ava1::hex::encode(&id)));
    let (mut single, mut had, mut begun) = (None, None, false);
    let mut attempt = async |s: Session| {
        let r = async {
            let single = match single {
                Some(known) => known,
                None => *single.insert(lone(&s, id, path).await?),
            };
            let flags = if single { gen::JF_SINGLE_FILE } else { 0 };
            if !begun {
                begin(&s, id, path, flags, &note).await?;
                begun = true;
            }
            let (mut job, m) = open_download(&s, id, path, flags, CREDIT).await?;
            let paths = || m.entries.iter().map(|e| e.path.as_str());
            let twice = || names::clash(paths()).map(|(a, b)| format!("{a:?} and {b:?} would be one file on this computer"));
            let open: Vec<_> = m.entries.iter().filter(|e| in_use(e)).map(|e| e.path.clone()).collect();
            let open = (!open.is_empty()).then(|| format!("a program on the console has this open, close it first: {}", names::some(&open)));
            let no = open.or_else(|| paths().chain([name]).find_map(|p| names::unstorable(p, cfg!(windows))));
            if let Some(message) = no.or_else(|| twice().filter(|_| cfg!(any(windows, target_os = "macos")))) {
                cancel(job).await;
                return Err(Stop::No(message));
            }
            had.get_or_insert_with(|| {
                let there = resumed(&job_dir(&jobs_dir, &id), &part(&to), single, &m);
                let whole: u64 = there.done.iter().filter_map(|i| m.entry(*i)).map(|e| e.size).sum();
                whole + there.partial.values().map(|r| r.covered()).sum::<u64>()
            });
            let o = RecvOptions {
                credit: CREDIT,
                flags,
                jobs_dir: jobs_dir.clone(),
                ordered: false,
                progress: progress.clone(),
                cancel: Arc::default(),
                progress_deadline: None,
            };
            let r = recv::download_run(&mut job, m, None, Arc::new(LocalSink::new(to.clone(), single)), o).await?;
            #[cfg(test)]
            if crate::backup::tests::the_end_gets_lost(&c.state) {
                return Err(Stop::Away("the last word got lost".into()));
            }
            Ok(r)
        };
        let r = r.await;
        s.close().await;
        r
    };
    let mut tries = Tries::new(c, progress.clone(), Some(s));
    let attempts = async {
        loop {
            let s = tries.session().await?;
            let r = attempt(s).await;
            if let Some(done) = tries.ended(r).await? {
                return Res::Ok(done);
            }
        }
    };
    let result = attempts.await;
    shown.abort();
    let r = result?;
    let _ = std::fs::remove_dir_all(job_dir(&jobs_dir, &id));
    let _ = std::fs::remove_file(&note);
    let mixed = std::mem::take(&mut *progress.changed_files.lock().unwrap()).into_iter().collect();
    let sent = r.bytes.saturating_sub(had.unwrap_or(0));
    Ok(Sent { dest: to.display().to_string(), files: r.files, bytes: r.bytes, sent, twice: 0, seconds: started.elapsed().as_secs_f64(), mixed })
}
/// Whether `path` is one file. A folder with one file in it looks the same; only in there is something to open.
/// `id`: of the download this is for. Asking gets one of its own from it, also the same each time: a console that needs
/// long to list a folder can then go on with that over the next connection.
async fn lone(s: &Session, mut id: [u8; 16], path: &str) -> Result<bool, SendError> {
    id[0] ^= 1;
    let (job, m) = open_download(s, id, path, gen::JF_SINGLE_FILE, 0).await?;
    cancel(job).await;
    Ok(match &m.entries[..] {
        [e] if e.kind == gen::ENTRY_FILE => !opens(s, &format!("{path}/{}", e.path)).await?,
        _ => false,
    })
}
impl From<SendError> for Stop {
    fn from(e: SendError) -> Self {
        match e {
            SendError::Disconnected(why) => Stop::Away(why),
            e @ SendError::OpenTimeout(_) => Stop::Away(e.to_string()),
            SendError::Refused { status, message } => Stop::No(reason(status, message)),
            e => Stop::No(e.to_string()),
        }
    }
}

/// A file or folder on the card.
#[derive(Debug, PartialEq, Eq)]
pub struct Found {
    pub name: String,
    pub folder: bool,
    /// How many files are in it, and their bytes. The console does not say it of what is at the top of the card.
    pub inside: Option<(u64, u64)>,
}
/// Everything in a folder of the card, as the console listed it: it always lists the whole of it, some 1000 files a second.
pub struct Tree {
    path: String,
    all: Vec<(String, bool, u64)>,
}
impl Tree {
    /// The folder it was asked for.
    pub fn is(&self, path: &str) -> bool {
        self.path == path.trim_end_matches('/')
    }
    /// What is directly in `path`, folders first. None when that is not in this tree.
    pub fn look(&self, path: &str) -> Option<Vec<Found>> {
        let inside = path.trim_end_matches('/').strip_prefix(&self.path)?;
        let inside = if inside.is_empty() { String::new() } else { format!("{}/", inside.strip_prefix('/')?) };
        let mut found = BTreeMap::<&str, (bool, u64, u64)>::new();
        for (path, folder, size) in &self.all {
            let Some(rest) = path.strip_prefix(&inside).filter(|r| !r.is_empty()) else { continue };
            let (name, deeper) = rest.split_once('/').map_or((rest, false), |(n, _)| (n, true));
            let f = found.entry(name).or_default();
            f.0 |= deeper || *folder;
            f.1 += u64::from(!folder);
            f.2 += size;
        }
        let is_there = inside.is_empty() || self.all.iter().any(|(p, folder, _)| p.starts_with(&inside) || *folder && *p == inside[..inside.len() - 1]);
        let found = found.into_iter().map(|(name, (folder, files, bytes))| Found { name: name.into(), folder, inside: Some((files, bytes)) });
        is_there.then(|| sorted(found.collect()))
    }
}
fn sorted(mut all: Vec<Found>) -> Vec<Found> {
    all.sort_by_key(|f| (!f.folder, f.name.to_lowercase()));
    all
}

/// What is at the top of the card, without what is not the person's own.
pub async fn top(c: &Client) -> Res<Vec<Found>> {
    let _console = c.hold().await?;
    let s = c.paired().await?;
    let card: CardList = read(&call(&s, METHOD_CARD_LIST, &[]).await?)?;
    s.close().await;
    let ours = card.entries.into_iter().filter(|e| !crate::backup::NOT_OURS.iter().any(|n| n.eq_ignore_ascii_case(&e.name)));
    Ok(sorted(ours.map(|e| Found { name: e.name, folder: e.folder != 0, inside: None }).collect()))
}
pub async fn tree(c: &Client, path: &str) -> Res<Tree> {
    let _console = c.hold().await?;
    let s = c.paired().await?;
    let (job, m) = open_download(&s, ava1::keys::random_bytes()?, path, 0, 0).await?;
    cancel(job).await;
    s.close().await;
    let all = m.entries.iter().map(|e| (e.path.clone(), e.kind != gen::ENTRY_FILE, e.size)).collect();
    Ok(Tree { path: path.trim_end_matches('/').into(), all })
}

/// Every file in a folder of the console: its path and size.
pub async fn list(c: &Client, path: &str) -> Res<Vec<(String, u64)>> {
    let _console = c.hold().await?;
    let s = c.paired().await?;
    let (job, m) = open_download(&s, ava1::keys::random_bytes()?, path, 0, 0).await?;
    cancel(job).await;
    s.close().await;
    Ok(m.entries.iter().filter(|e| e.kind == gen::ENTRY_FILE).map(|e| (e.path.clone(), e.size)).collect())
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::Ordering::SeqCst;

    use super::*;
    use crate::stand_in::{Bench, Restless};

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

    /// Bytes that are nowhere twice, so that a piece in the wrong place shows.
    fn big(mib: usize) -> Vec<u8> {
        let mut b = vec![0; mib << 20];
        blake3::Hasher::new().finalize_xof().fill(&mut b);
        b
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_download_goes_on_however_often_the_network_breaks() {
        let b = Bench::new("breaks").await;
        let data = big(40);
        b.console.speed.store(40 << 20, SeqCst);
        b.put("switch/app/big.bin", &data);
        b.put("switch/app/small.txt", b"small");
        let to = b.dir.join("here");
        // Of a folder, and of a lone file.
        for (what, at) in [("/switch/app", "app/big.bin"), ("/switch/app/big.bin", "big.bin")] {
            b.console.cuts.store(0, SeqCst);
            b.console.cut_again.store(16 << 20, SeqCst);
            b.console.cut_after.store(16 << 20, SeqCst);
            b.sent();
            let r = get(&b.client, what, &to).await.unwrap();
            b.console.cut_again.store(0, SeqCst);
            let (cuts, sent) = (b.console.cuts.load(SeqCst), b.sent() >> 20);
            assert!(cuts >= 2, "{what}: the network did not break: {cuts}");
            // What came in the last moment before each break goes twice: progress is noted four times a second.
            assert!(cuts <= 9 && sent < 40 + cuts * 14, "{what}: {sent} MiB for 40 over {cuts} breaks: it started over");
            assert!(std::fs::read(to.join(at)).unwrap() == data, "{what}");
            assert_eq!(r.bytes, r.sent);
        }
        assert_eq!(std::fs::read_dir(b.client.state.join("receive")).unwrap().count(), 0, "nothing is left of it");
        assert!(!to.join("app.ava-part").exists() && !to.join("big.bin.ava-part").exists());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn the_same_download_again_goes_on_where_it_stopped() {
        let b = Bench::new("again").await;
        let data = big(40);
        b.console.speed.store(40 << 20, SeqCst);
        b.put("switch/big.bin", &data);
        let to = b.dir.join("here");
        let jobs = b.client.state.join("receive");
        // The network goes away, and while it waits for the console the program is closed.
        b.console.cut_after.store(30 << 20, SeqCst);
        let gone = async {
            while b.console.cuts.load(SeqCst) == 0 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        };
        tokio::select! {
            r = get(&b.client, "/switch/big.bin", &to) => panic!("too fast: {}", r.is_ok()),
            () = gone => {}
        }
        b.sent();
        assert!(!to.join("big.bin").exists());
        let old = jobs.join("from an old version");
        std::fs::create_dir(&old).unwrap();
        #[cfg(unix)] // Windows opens no folder this way
        std::fs::File::open(&old).unwrap().set_modified(std::time::SystemTime::now() - NOTES * 2).unwrap();
        let r = get(&b.client, "/switch/big.bin", &to).await.unwrap();
        assert!(std::fs::read(to.join("big.bin")).unwrap() == data);
        let sent = b.sent();
        assert!(r.sent < r.bytes && sent < 30 << 20, "all of it came again: it says {}, {sent} were sent", r.sent);
        #[cfg(unix)]
        assert_eq!(std::fs::read_dir(&jobs).unwrap().count(), 0, "the old one is gone too");
        // Another version of the file: nothing of the first one stays in it.
        std::fs::remove_file(to.join("big.bin")).unwrap();
        b.put("switch/big.bin", b"new");
        get(&b.client, "/switch/big.bin", &to).await.unwrap();
        assert_eq!(std::fs::read(to.join("big.bin")).unwrap(), b"new");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_download_that_is_complete_is_not_made_again() {
        let b = Bench::new("get-end").await;
        let data = big(12);
        b.put("switch/app/big.bin", &data);
        b.put("switch/app/small.txt", b"small");
        let to = b.dir.join("here");
        let lost = b.client.state.join(crate::backup::tests::LOSE_THE_END);
        for (what, at) in [("/switch/app", "app/big.bin"), ("/switch/app/big.bin", "big.bin")] {
            std::fs::write(&lost, "0").unwrap();
            b.sent();
            get(&b.client, what, &to).await.unwrap();
            assert!(!lost.exists() && b.sent() >> 20 < 14, "{what} came twice");
            assert!(std::fs::read(to.join(at)).unwrap() == data, "{what}");

            // The program is closed at that moment, and somebody deletes the copy: it is made anew.
            let _ = std::fs::remove_dir_all(&to);
            std::fs::write(&lost, "0").unwrap();
            let gone = async {
                while lost.exists() {
                    tokio::time::sleep(Duration::from_millis(1)).await;
                }
            };
            tokio::select! {
                r = get(&b.client, what, &to) => panic!("too fast: {}", r.is_ok()),
                () = gone => {}
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
            std::fs::remove_dir_all(&to).unwrap();
            get(&b.client, what, &to).await.unwrap();
            assert!(std::fs::read(to.join(at)).unwrap() == data, "{what}");
        }
        assert_eq!(std::fs::read_dir(b.client.state.join("receive")).unwrap().count(), 0);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn another_uploads_unfinished_files_are_said_at_once() {
        let b = Bench::new("unfinished").await;
        let from = b.dir.join("app");
        std::fs::create_dir(&from).unwrap();
        std::fs::write(from.join("a.nro"), b"program").unwrap();
        *b.console.busy_because.lock().unwrap() = Some(format!("{}: go on with it", crate::push::UNFINISHED));
        b.console.busy.store(1, SeqCst); // asked again, it would say yes
        let why = send(&b.client, &from, "/switch").await.err().unwrap().to_string();
        assert!(why.contains("delete /switch/app.ava-part on the SD card"), "{why}");
        // Busy with anything else passes: it is asked again.
        *b.console.busy_because.lock().unwrap() = Some("the console is finishing this job's files; try again".into());
        b.console.busy.store(1, SeqCst);
        assert_eq!(send(&b.client, &from, "/switch").await.unwrap().files, 1);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_folder_with_one_file_stays_a_folder() {
        let b = Bench::new("get-one").await;
        b.put("switch/one file/a.bin", b"a");
        b.put("switch/empty/a.bin", b"");
        b.put("switch/same/same", b"same");
        b.put("switch/deep/y/a.bin", b"deep");
        b.put("switch/lone", b"lone");
        let to = b.dir.join("here");
        for what in ["one file", "empty", "same", "deep", "lone"] {
            get(&b.client, &format!("/switch/{what}"), &to).await.unwrap();
        }
        assert_eq!(crate::backup::tests::tree(&to), crate::backup::tests::tree(&b.dir.join("sd/switch")));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn shows_what_is_on_the_card() {
        let b = Bench::new("look").await;
        b.put("switch/app/a.nro", b"program");
        b.put("switch/app/data/b", b"xy");
        b.put("switch/Z.nro", b"z");
        b.put("Nintendo/Contents/x", b"not the person's");
        b.put("boot.dat", b"boot");
        let found = |name: &str, folder, inside| Found { name: name.into(), folder, inside };
        assert_eq!(top(&b.client).await.unwrap(), [found("switch", true, None), found("boot.dat", false, None)]);
        std::fs::create_dir(b.dir.join("sd/switch/empty")).unwrap();
        let t = tree(&b.client, "/switch").await.unwrap();
        let one = |n| Some((n, n));
        assert_eq!(t.look("/switch").unwrap(), [found("app", true, Some((2, 9))), found("empty", true, one(0)), found("Z.nro", false, one(1))]);
        assert_eq!(t.look("/switch/app/").unwrap(), [found("data", true, Some((1, 2))), found("a.nro", false, Some((1, 7)))]);
        assert_eq!(t.look("/switch/empty").unwrap(), []);
        assert!(t.look("/switch/ap").is_none() && t.look("/switch/app/no").is_none() && t.look("/switchx").is_none() && t.look("/").is_none());
        assert!(tree(&b.client, "/nothing").await.is_err());
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_folder_sent_over_another_leaves_the_rest_of_it() {
        let b = Bench::new("over").await;
        b.put("switch/app/a.nro", b"old");
        b.put("switch/app/settings.ini", b"mine");
        let new = b.dir.join("app");
        std::fs::create_dir_all(new.join("lib")).unwrap();
        std::fs::write(new.join("a.nro"), b"newer").unwrap();
        std::fs::write(new.join("lib/x"), b"x").unwrap();
        send(&b.client, &new, "/switch").await.unwrap();
        let on = |p: &str| std::fs::read(b.dir.join("sd/switch/app").join(p)).unwrap();
        assert_eq!((on("a.nro"), on("settings.ini"), on("lib/x")), (b"newer".to_vec(), b"mine".to_vec(), b"x".to_vec()));
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn says_which_files_changed_on_the_way() {
        let b = Bench::new("changed").await;
        b.put("switch/app/big", &vec![7; 8 << 20]);
        b.put("switch/app/other", b"holds still");
        let to = b.dir.join("here");
        let writer = Restless::new(b.dir.join("sd/switch/app/big"));
        assert_eq!(get(&b.client, "/switch/app", &to).await.unwrap().mixed, ["big"]);
        drop(writer);
        let writer = Restless::new(to.join("app/big"));
        let sent = send(&b.client, &to.join("app"), "/new").await.unwrap();
        drop(writer);
        assert!(sent.warning().unwrap().ends_with("Copy them again: big"));
        let sent = send(&b.client, &to.join("app"), "/again").await.unwrap();
        assert!(sent.warning().is_none());
        assert!(std::fs::read(b.dir.join("sd/again/app/big")).unwrap() == std::fs::read(to.join("app/big")).unwrap());
    }
}
