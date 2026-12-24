//! `backup` against AVA1's own node in Rust, playing the console: a folder as the SD card, with the saves
//! under the path the helper gives them.
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::Mutex;

use ava1::conn::Frame;
use ava1::gen::{JobOpen, JobOpenAck};
use ava1::host::FolderHost;
use ava1::keys::Identity;
use ava1::peers::PeerStore;
use ava1::router::{JobHost, JobLink};
use ava1::server::{serve, ServerCtx};
use ava1::session::RpcReply;
use ava1::wire::FrameMessage;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

use super::*;
use crate::ns2_gen::{CardEntry, RestoreBegun, RestoreState};
use crate::versions::How;

/// The helper's paths start with "/", and a missing one is said as the C library says it.
struct Card(FolderHost);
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
        if open.kind == gen::JOB_DOWNLOAD && !self.0.root.join(&open.root).exists() {
            let ack = JobOpenAck {
                job_id: open.job_id,
                status: gen::ERR_PATH,
                credit: 0,
                staged: 0,
                workers: 0,
                message: Some(format!("/{}: No such file or directory", open.root)),
            };
            tokio::spawn(async move { link.control.send(&ack).await });
            return;
        }
        assert_eq!(first.ty, JobOpen::TYPE);
        first.body = open.to_bytes().unwrap().into();
        self.0.accept(link, first, peer);
    }
}

#[derive(Default)]
pub struct Console {
    /// The next restore: agree to it, or not.
    pub refuse: std::sync::atomic::AtomicBool,
    /// Every plan that was asked for.
    pub plans: Mutex<Vec<String>>,
    failed: Mutex<Option<String>>,
    saves: Mutex<Vec<SaveInfo>>,
    /// Saves a running game holds.
    in_use: Mutex<HashSet<u64>>,
    opened: Mutex<Vec<u64>>,
    /// Bytes the console may still send before the network goes away once; and all it sent.
    cut_after: AtomicU64,
    sent: AtomicU64,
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
                std::fs::rename(sd.join("config/ns2upload/restore/new/files").join(n), at(p)).unwrap();
            }
            _ => panic!("{line}"),
        }
    }
}

async fn pipe(mut from: impl AsyncReadExt + Unpin, mut to: impl AsyncWriteExt + Unpin, c: Arc<Console>, count: bool) {
    let mut b = vec![0; 16 << 10];
    while let Ok(n @ 1..) = from.read(&mut b).await {
        if count {
            c.sent.fetch_add(n as u64, SeqCst);
            if c.cut_after.try_update(SeqCst, SeqCst, |a| a.checked_sub(n as u64)).is_err() {
                c.cut_after.store(u64::MAX, SeqCst); // once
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
        let (host_id, me) = (Identity::generate().unwrap(), Identity::generate().unwrap());
        let (mut knows_me, mut knows_host) = (PeerStore::in_memory(), PeerStore::in_memory());
        knows_me.add(me.public(), "test").unwrap();
        knows_host.add(host_id.public(), "console").unwrap();
        let c = console.clone();
        let sd = dir.join("sd");
        let rpc = Box::new(move |method, body: &[u8]| {
            let ok = |body| RpcReply { status: gen::STATUS_OK, body };
            match method {
                gen::METHOD_NODE_INFO => ok(gen::NodeInfo { name: "Switch 2".into(), ..Default::default() }.to_bytes().unwrap()),
                ns2_gen::METHOD_CARD_LIST => {
                    let all = std::fs::read_dir(&sd).unwrap().map(|e| e.unwrap());
                    let entries = all
                        .map(|e| CardEntry { name: e.file_name().into_string().unwrap(), folder: e.path().is_dir().into() })
                        .filter(|e| e.name != ".ns2-saves")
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
                ns2_gen::METHOD_SAVE_CLOSE => ok(SaveClosed { too_deep: 3 }.to_bytes().unwrap()),
                _ => RpcReply { status: gen::ERR_UNKNOWN_METHOD, body: vec![] },
            }
        });
        let host = Card(FolderHost { root: dir.join("sd"), jobs_dir: dir.join("host-jobs") });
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
                let (c1, c2) = (c.clone(), c.clone());
                tokio::spawn(async move { tokio::select! { () = pipe(nr, fw, c1, false) => {}, () = pipe(fr, nw, c2, true) => {} } });
            }
        });
        let client =
            Client { addr, state: dir.join("state"), me: Arc::new(me), peers: Arc::new(Mutex::new(knows_host)), say: Arc::new(|_| {}) };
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
    fn at(&self, version: &Option<String>, path: &str) -> PathBuf {
        self.root().join(version.as_ref().unwrap()).join(path)
    }
    fn sent(&self) -> u64 {
        self.console.sent.swap(0, SeqCst)
    }
}

/// Every file under `dir` and its contents.
pub fn tree(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let (mut out, mut dirs) = (BTreeMap::new(), vec![dir.to_path_buf()]);
    while let Some(d) = dirs.pop() {
        for e in std::fs::read_dir(d).unwrap().map(|e| e.unwrap().path()) {
            if e.is_dir() {
                dirs.push(e);
            } else {
                out.insert(e.strip_prefix(dir).unwrap().into(), std::fs::read(&e).unwrap());
            }
        }
    }
    out
}
fn noise(n: usize, seed: u8) -> Vec<u8> {
    let mut b = vec![0; n];
    blake3::Hasher::new().update(&[seed]).finalize_xof().fill(&mut b);
    b
}
pub const KART: &str = "0100000000001000";

#[tokio::test(flavor = "multi_thread")]
async fn versions_share_what_did_not_change() {
    let b = Bench::new("versions").await;
    b.put("switch/app.nro", &noise(3 << 20, 1));
    b.put("switch/app/settings.ini", b"volume=1");
    b.put("switch/app/empty", b"");
    b.put("config/x/y", b"z");
    b.put("hbmenu.nro", b"menu");
    b.put("Nintendo/Contents/x", b"the console's own");
    std::fs::File::create(b.dir.join("sd/switch/game.xci")).unwrap().set_len(20 << 20).unwrap();
    b.save(7, "Anna", 1, b"level 1");
    b.save(8, "Ben", 1, b"level 9");

    let one = b.run().await;
    assert!(one.problems.is_empty() && one.last.is_none());
    assert_eq!(one.left_out, (1, 20 << 20));
    let mut want = tree(&b.dir.join("sd/switch"));
    want.remove(Path::new("game.xci"));
    assert_eq!(tree(&b.at(&one.made, "setup/switch")), want);
    assert_eq!(std::fs::read(b.at(&one.made, "setup/hbmenu.nro")).unwrap(), b"menu");
    assert!(!b.at(&one.made, "setup/Nintendo").exists());
    assert_eq!(std::fs::read(b.at(&one.made, &format!("saves/Anna/{KART}/slot/a"))).unwrap(), b"level 1");
    b.sent();
    b.console.opened.lock().unwrap().clear();

    // Nothing changed: no version, hardly any traffic, no save opened.
    let same = b.run().await;
    assert!(same.made.is_none() && same.last == one.made);
    assert!(b.sent() < 100_000);
    assert!(b.console.opened.lock().unwrap().is_empty());
    assert!(!b.root().join(UNFINISHED).exists());

    // A new date alone is no change either, and is learned: the next run does not fetch it again.
    let app = b.dir.join("sd/switch/app.nro");
    let touch = |t| std::fs::File::options().write(true).open(&app).unwrap().set_modified(t).unwrap();
    touch(std::time::UNIX_EPOCH + Duration::from_secs(1_700_000_000));
    assert!(b.run().await.made.is_none());
    assert!(b.sent() > 3 << 20);
    assert!(b.run().await.made.is_none());
    assert!(b.sent() < 100_000);

    let deep = |o: &Outcome| o.too_deep.iter().map(|(_, n)| *n).collect::<Vec<_>>();
    assert!(deep(&one) == [3, 3] && deep(&same) == [3, 3]); // remembered for a save that is not opened again

    // One save, one setting: the rest is the same file on the disk, and the old version stays as it was.
    let before = tree(&b.at(&one.made, ""));
    b.save(7, "Anna", 2, b"level 2");
    b.put("switch/app/settings.ini", b"volume=11");
    std::fs::remove_file(b.dir.join("sd/config/x/y")).unwrap();
    std::thread::sleep(Duration::from_secs(1)); // a version's name counts in seconds
    let two = b.run().await;
    let what: Vec<_> = two.changes.iter().map(|c| (c.how, c.item.as_str(), c.path.as_deref().unwrap())).collect();
    assert_eq!(what, [(How::Changed, "Kart (Anna)", "slot/a"), (How::Gone, "/config", "x/y"), (How::Changed, "/switch", "app/settings.ini")]);
    assert_eq!(std::fs::read(b.at(&two.made, &format!("saves/Anna/{KART}/slot/a"))).unwrap(), b"level 2");
    assert_eq!(*b.console.opened.lock().unwrap(), [7]);
    assert_eq!(tree(&b.at(&one.made, "")), before);
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let inode = |v: &Outcome| std::fs::metadata(b.at(&v.made, "setup/switch/app.nro")).unwrap().ino();
        assert_eq!(inode(&one), inode(&two));
    }
    assert!(std::fs::metadata(b.at(&two.made, "setup/switch/app.nro")).unwrap().permissions().readonly());
    assert_eq!(history(&b.root()).unwrap().len(), 2);

    // Left out on request, and the next time without being asked.
    std::thread::sleep(Duration::from_secs(1));
    let three = b.without(Some(vec!["switch".into()])).await;
    assert!(three.made.is_some() && !b.at(&three.made, "setup/switch").exists());
    assert!(b.run().await.made.is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_save_in_use_keeps_its_last_copy() {
    let b = Bench::new("in-use").await;
    b.save(7, "Anna", 1, b"level 1");
    b.save(8, "Anna", 1, b"theirs"); // another user of that name
    let one = b.run().await;
    let anna = format!("saves/Anna 07000000/{KART}/slot/a");
    assert_eq!(std::fs::read(b.at(&one.made, &anna)).unwrap(), b"level 1");

    b.save(7, "Anna", 2, b"level 2");
    b.save(9, "Cleo", 1, b"new");
    b.console.in_use.lock().unwrap().extend([7, 9]);
    std::thread::sleep(Duration::from_secs(1));
    let two = b.run().await;
    assert_eq!(two.problems.len(), 2, "{:?}", two.problems);
    assert!(two.made.is_none(), "nothing new could be read");
    // Once the game is closed both are fetched.
    b.console.in_use.lock().unwrap().clear();
    let three = b.run().await;
    assert!(three.problems.is_empty());
    assert_eq!(std::fs::read(b.at(&three.made, &anna)).unwrap(), b"level 2");
    assert_eq!(std::fs::read(b.at(&three.made, &format!("saves/Cleo/{KART}/slot/a"))).unwrap(), b"new");
    assert_eq!(std::fs::read(b.at(&one.made, &anna)).unwrap(), b"level 1");
}

#[tokio::test(flavor = "multi_thread")]
async fn goes_on_after_the_network_went_away() {
    let b = Bench::new("cut").await;
    b.save(7, "Anna", 1, b"level 1");
    for i in 0..40 {
        b.put(&format!("switch/big{i}"), &noise(1 << 20, i));
        b.put(&format!("kaihen/small{i}"), &noise(3000, i));
    }
    b.put("switch/huge", &noise(60 << 20, 99));
    b.console.cut_after.store(70 << 20, SeqCst);
    let one = b.run().await;
    assert_eq!(b.console.cut_after.load(SeqCst) >> 40, u64::MAX >> 40, "the network did go away");
    for d in ["switch", "kaihen"] {
        assert!(tree(&b.at(&one.made, &format!("setup/{d}"))) == tree(&b.dir.join("sd").join(d)), "{d} differs");
    }
    let sent = b.sent() >> 20;
    assert!(sent < 145, "sent {sent} MiB for 100: it started over"); // up to a window (32 MiB) goes twice
    assert!(!b.at(&one.made, ".jobs").exists());
}
