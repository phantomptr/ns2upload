//! A stand-in for the console in tests: AVA1's own node in Rust, with a folder as the SD card and the saves
//! under the path the helper gives them. It answers the helper's calls (schema/ns2.toml).
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Mutex};

use ava1::conn::Frame;
use ava1::gen::{self, JobOpen, JobOpenAck};
use ava1::host::FolderHost;
use ava1::keys::Identity;
use ava1::peers::PeerStore;
use ava1::router::{JobHost, JobLink};
use ava1::server::{serve, ServerCtx};
use ava1::session::RpcReply;
use ava1::wire::{FrameMessage, Message};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use crate::backup::{backup, Outcome};
use crate::client::Client;
use crate::ns2_gen::{self, CardEntry, CardList, RestoreBegun, RestoreState, SaveClosed, SaveInfo, SaveList, SaveOpened, SaveRef};

/// The helper's paths start with "/", and a missing one is said as the C library says it.
struct Card(FolderHost, Arc<Console>);
/// The stand-in's games all have this picture, 20 times.
pub const COVER: &[u8] = b"\xff\xd8\xff\xe0cover";
impl Console {
    pub fn in_use(&self) -> std::sync::MutexGuard<'_, HashSet<u64>> {
        self.in_use.lock().unwrap()
    }
    pub fn forget(&self, id: u64) {
        self.saves.lock().unwrap().retain(|s| s.save_id != id);
    }
}
impl JobHost for Card {
    fn accept(&self, link: JobLink, mut first: Frame, peer: [u8; 32]) {
        let mut open: JobOpen = first.decode().unwrap();
        open.root = open.root.trim_start_matches('/').into();
        let no = self.1.unreadable.lock().unwrap().contains(&open.root);
        let busy = self.1.busy.try_update(SeqCst, SeqCst, |n| n.checked_sub(1)).is_ok();
        if busy || no || open.kind == gen::JOB_DOWNLOAD && !self.0.root.join(&open.root).exists() {
            let ack = JobOpenAck {
                job_id: open.job_id,
                status: if busy { gen::ERR_BUSY } else { gen::ERR_PATH },
                credit: 0,
                staged: 0,
                workers: 0,
                run: open.run,
                message: if busy {
                    self.1.busy_because.lock().unwrap().clone()
                } else {
                    Some(format!("/{}: No such file or directory", open.root))
                },
            };
            tokio::spawn(async move { link.control.send(&ack).await });
            return;
        }
        assert_eq!(first.ty, JobOpen::TYPE);
        if open.kind == gen::JOB_DOWNLOAD {
            // As AVA1's C sender: it looks at what is there and not at how it was asked for.
            open.flags &= !gen::JF_SINGLE_FILE;
            if self.0.root.join(&open.root).is_file() {
                open.flags |= gen::JF_SINGLE_FILE;
            }
        }
        first.body = open.to_bytes().unwrap();
        self.0.accept(link, first, peer);
    }
}

#[derive(Default)]
pub struct Console {
    /// The next restore: agree to it, or not.
    pub refuse: std::sync::atomic::AtomicBool,
    /// Every plan that was asked for.
    pub plans: Mutex<Vec<String>>,
    /// The helper as a plugin, with this game open.
    pub background: Mutex<Option<u64>>,
    failed: Mutex<Option<String>>,
    /// A helper from before 0.0.8: it knows neither backup.done nor game.cover.
    pub old: std::sync::atomic::AtomicBool,
    /// What the last finished backup has: save and commit number.
    pub told: Mutex<Vec<(u64, u64)>>,
    pub saves: Mutex<Vec<SaveInfo>>,
    /// Saves a running game holds.
    pub in_use: Mutex<HashSet<u64>>,
    pub opened: Mutex<Vec<u64>>,
    /// Bytes the console may still send before the network goes away once; and all it sent.
    pub cut_after: AtomicU64,
    /// The same again each time, not only once. 0: only once.
    pub cut_again: AtomicU64,
    pub cuts: AtomicU64,
    /// Ends every connection there is.
    broke: tokio::sync::Notify,
    /// Bytes a second over all connections from the console. 0: as fast as it goes, which is some GB.
    pub speed: AtomicU64,
    /// When the next bytes may leave at that speed.
    free: Mutex<Option<tokio::time::Instant>>,
    pub sent: AtomicU64,
    /// Transfers it will refuse as busy, without a reason, as while it still ends one of the same id.
    pub busy: AtomicU64,
    /// What it says with that, if it does give a reason.
    pub busy_because: Mutex<Option<String>>,
    /// What is at the top of the card and cannot be read.
    pub unreadable: Mutex<HashSet<String>>,
    /// The version of its system, once it says one.
    pub firmware: Mutex<Option<String>>,
    /// Names it says are at the top of the card besides those that are.
    pub also: Mutex<Vec<String>>,
}

pub struct Bench {
    pub dir: PathBuf,
    pub console: Arc<Console>,
    pub client: Client,
}
impl Drop for Bench {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Writes to a file again and again, until it is dropped. Its date stays the same in whole seconds, as a manifest has it.
pub struct Restless(Arc<std::sync::atomic::AtomicBool>, Option<std::thread::JoinHandle<()>>);
impl Restless {
    pub fn new(file: PathBuf) -> Self {
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stopped = stop.clone();
        let f = std::fs::File::options().write(true).open(file).unwrap();
        let mut n = 0u32;
        let mut write = move || {
            n += 1;
            std::io::Seek::rewind(&mut &f).unwrap();
            std::io::Write::write_all(&mut &f, &n.to_le_bytes()).unwrap();
            // Windows counts in steps of 100 ns.
            f.set_modified(std::time::UNIX_EPOCH + std::time::Duration::new(1_700_000_000, n * 100)).unwrap();
        };
        write();
        let writer = std::thread::spawn(move || {
            while !stopped.load(SeqCst) {
                write();
                std::thread::sleep(std::time::Duration::from_micros(100));
            }
        });
        Self(stop, Some(writer))
    }
}
impl Drop for Restless {
    fn drop(&mut self) {
        self.0.store(true, SeqCst);
        let _ = self.1.take().unwrap().join();
    }
}

/// What helper/source/swap.c does with a plan, without its care.
fn exchange(sd: &Path, plan: &str, c: &Console) {
    let mut top = sd.to_path_buf();
    for line in plan.lines().skip(1) {
        let (word, rest) = line.split_once(' ').unwrap();
        let at = |p: &str| top.join(p.trim_start_matches('/'));
        match word {
            "save" => {
                top = sd.join(".ns2-saves").join(rest);
                let id = u64::from_str_radix(rest, 16).unwrap();
                let mut saves = c.saves.lock().unwrap();
                let s = saves.iter_mut().find(|s| s.save_id == id).unwrap();
                s.commit = s.commit.map(|n| n + 1000);
            }
            "dir" => std::fs::create_dir(at(rest)).unwrap(),
            "del" => std::fs::remove_file(at(rest)).unwrap(),
            "rmdir" => drop(std::fs::remove_dir(at(rest))),
            "put" => {
                let (n, p) = rest.split_once(' ').unwrap();
                let new = sd.join("config/ns2upload/restore/new/files").join(n);
                // The console dates a file when it writes it, so that can be the second in which the old one was written.
                if let Ok(old) = std::fs::metadata(at(p)) {
                    std::fs::File::options().write(true).open(&new).unwrap().set_modified(old.modified().unwrap()).unwrap();
                }
                std::fs::rename(new, at(p)).unwrap();
            }
            _ => panic!("{line}"),
        }
    }
}

async fn pipe(mut from: impl AsyncReadExt + Unpin, mut to: impl AsyncWriteExt + Unpin, c: Arc<Console>, count: bool) {
    let mut b = vec![0; 16 << 10];
    while let Ok(n @ 1..) = from.read(&mut b).await {
        if count {
            let speed = c.speed.load(SeqCst);
            if speed > 0 {
                let at = {
                    let mut free = c.free.lock().unwrap();
                    let now = tokio::time::Instant::now();
                    let at = free.unwrap_or(now).max(now) + std::time::Duration::from_secs_f64(n as f64 / speed as f64);
                    *free.insert(at)
                };
                tokio::time::sleep_until(at).await;
            }
            c.sent.fetch_add(n as u64, SeqCst);
            if c.cut_after.try_update(SeqCst, SeqCst, |a| a.checked_sub(n as u64)).is_err() {
                let again = c.cut_again.load(SeqCst);
                c.cut_after.store(if again == 0 { u64::MAX } else { again }, SeqCst);
                c.cuts.fetch_add(1, SeqCst);
                c.broke.notify_waiters();
                return;
            }
        }
        if to.write_all(&b[..n]).await.is_err() {
            return;
        }
    }
}

impl Bench {
    pub async fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("ns2-backup-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sd")).unwrap();
        std::fs::create_dir_all(dir.join("state")).unwrap();
        let console = Arc::new(Console { cut_after: u64::MAX.into(), ..Default::default() });
        // The client's key and what it trusts are in its state folder, for a program that starts from there.
        let state = dir.join("state");
        let (host_id, me) = (Identity::generate().unwrap(), Identity::load_or_create(&state.join("identity")).unwrap());
        let (mut knows_me, mut knows_host) = (PeerStore::in_memory(), PeerStore::load(&state.join("peers")).unwrap());
        knows_me.add(me.public(), "test").unwrap();
        knows_host.add(host_id.public(), "console").unwrap();
        let c = console.clone();
        let sd = dir.join("sd");
        let rpc = Box::new(move |method, body: &[u8]| {
            let ok = |body| RpcReply { status: gen::STATUS_OK, body };
            match method {
                gen::METHOD_NODE_INFO => ok(gen::NodeInfo { name: "Switch 2".into(), firmware: c.firmware.lock().unwrap().clone(), ..Default::default() }.to_bytes().unwrap()),
                ns2_gen::METHOD_CARD_LIST => {
                    let all = std::fs::read_dir(&sd).unwrap().map(|e| e.unwrap());
                    let also = c.also.lock().unwrap().iter().map(|n| CardEntry { name: n.clone(), folder: 0 }).collect::<Vec<_>>();
                    let entries = all
                        .map(|e| CardEntry { name: e.file_name().into_string().unwrap(), folder: e.path().is_dir().into() })
                        .filter(|e| e.name != ".ns2-saves")
                        .chain(also)
                        .collect();
                    ok(CardList { entries }.to_bytes().unwrap())
                }
                ns2_gen::METHOD_SAVE_LIST => ok(SaveList { saves: c.saves.lock().unwrap().clone() }.to_bytes().unwrap()),
                ns2_gen::METHOD_SAVE_OPEN => {
                    let id = SaveRef::decode(body).unwrap().save_id;
                    if c.in_use.lock().unwrap().contains(&id) {
                        return RpcReply { status: gen::ERR_BUSY, body: b"close the game first".to_vec() };
                    }
                    c.opened.lock().unwrap().push(id);
                    ok(SaveOpened { root: format!("/.ns2-saves/{id:016x}") }.to_bytes().unwrap())
                }
                ns2_gen::METHOD_RESTORE_BEGIN => {
                    let _ = std::fs::remove_dir_all(sd.join("config/ns2upload"));
                    ok(RestoreBegun { root: "/config/ns2upload/restore/new".into() }.to_bytes().unwrap())
                }
                ns2_gen::METHOD_RESTORE_ASK => {
                    let plan = std::fs::read_to_string(sd.join("config/ns2upload/restore/new/plan")).unwrap();
                    let refused = c.refuse.load(SeqCst);
                    if !refused {
                        exchange(&sd, &plan, &c);
                    }
                    std::fs::remove_dir_all(sd.join("config/ns2upload")).unwrap();
                    c.plans.lock().unwrap().push(plan);
                    *c.failed.lock().unwrap() = refused.then(|| "It was refused on the console".into());
                    ok(vec![])
                }
                ns2_gen::METHOD_RESTORE_STATE => {
                    let message = c.failed.lock().unwrap().clone();
                    let state = if message.is_some() { ns2_gen::RESTORE_FAILED } else { ns2_gen::RESTORE_DONE };
                    ok(RestoreState { state, message: message.unwrap_or_default(), ..Default::default() }.to_bytes().unwrap())
                }
                ns2_gen::METHOD_HELPER_MODE => match *c.background.lock().unwrap() {
                    Some(game) => ok(ns2_gen::HelperMode { background: 1, game }.to_bytes().unwrap()),
                    None => RpcReply { status: gen::ERR_UNKNOWN_METHOD, body: vec![] }, // as an older helper
                },
                ns2_gen::METHOD_SAVE_CLOSE => ok(SaveClosed { too_deep: 3 }.to_bytes().unwrap()),
                ns2_gen::METHOD_BACKUP_DONE if !c.old.load(SeqCst) => {
                    *c.told.lock().unwrap() = ns2_gen::BackupDone::decode(body).unwrap().saves.iter().map(|s| (s.save_id, s.commit)).collect();
                    ok(vec![])
                }
                ns2_gen::METHOD_GAME_COVER if !c.old.load(SeqCst) => {
                    let at = ns2_gen::CoverRef::decode(body).unwrap().at as usize;
                    let all = COVER.repeat(20);
                    ok(ns2_gen::GameCover { size: all.len() as u32, part: all[at..(at + 50).min(all.len())].to_vec() }.to_bytes().unwrap())
                }
                _ => RpcReply { status: gen::ERR_UNKNOWN_METHOD, body: vec![] },
            }
        });
        let host = Card(FolderHost { root: dir.join("sd"), jobs_dir: dir.join("host-jobs") }, console.clone());
        let limits = ava1::server::Limits { conns_per_ip: 1000, ..Default::default() };
        let ctx = ServerCtx::new(host_id, "Switch 2", knows_me, rpc).with_jobs(Arc::new(host)).with_limits(limits);
        let real = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let to = real.local_addr().unwrap();
        tokio::spawn(serve(real, Arc::new(ctx)));
        let front = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = front.local_addr().unwrap().to_string();
        let c = console.clone();
        tokio::spawn(async move {
            while let Ok((near, _)) = front.accept().await {
                let far = TcpStream::connect(to).await.unwrap();
                let ((nr, nw), (fr, fw)) = (near.into_split(), far.into_split());
                let (c0, c1, c2) = (c.clone(), c.clone(), c.clone());
                tokio::spawn(async move { tokio::select! { () = pipe(nr, fw, c1, false) => {}, () = pipe(fr, nw, c2, true) => {}, () = c0.broke.notified() => {} } });
            }
        });
        let client = Client { addr, state, me: Arc::new(me), peers: Arc::new(Mutex::new(knows_host)), say: Arc::new(|_| {}) };
        Self { dir, console, client }
    }
    pub fn put(&self, path: &str, data: &[u8]) {
        let p = self.dir.join("sd").join(path);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, data).unwrap();
    }
    /// A save on the console, as it is after the game's save number `commit`.
    pub fn save(&self, id: u64, user: &str, commit: u64, data: &[u8]) {
        self.put(&format!(".ns2-saves/{id:016x}/slot/a"), data);
        let mut s = self.console.saves.lock().unwrap();
        s.retain(|s| s.save_id != id);
        let mut user_id = [0; 16];
        user_id[0] = id as u8;
        let title = "Kart".into();
        s.push(SaveInfo { save_id: id, title_id: 0x0100_0000_0000_1000, kind: 1, user_id, user: user.into(), title, commit: Some(commit), saved_at: None });
    }
    pub fn root(&self) -> PathBuf {
        self.dir.join("backups")
    }
    pub async fn run(&self) -> Outcome {
        self.without(None).await
    }
    pub async fn without(&self, names: Option<Vec<String>>) -> Outcome {
        backup(&self.client, &self.root(), names).await.unwrap()
    }
    pub fn at(&self, version: &Option<String>, path: &str) -> PathBuf {
        self.root().join(version.as_ref().unwrap()).join(path)
    }
    pub fn sent(&self) -> u64 {
        self.console.sent.swap(0, SeqCst)
    }
}

