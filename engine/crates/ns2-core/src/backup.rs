//! `ns2 backup`: every save and the homebrew setup, as a new version beside the older ones.
//!
//! Only reads from the console. A file the last version has, with the same size and date, is not sent
//! again; a save whose commit number is the same is not even opened.
use std::collections::{BTreeSet, HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ava1::gen;
use ava1::journal::{job_dir, Journal, State};
use ava1::manifest::Manifest;
use ava1::packlog::{LoggedGroup, PackOpts};
use ava1::ranges::{Need, RangeSet};
use ava1::recv::{download_run, LocalSink, RecvOptions, Sink};
use ava1::send::{Progress, SendError};
use ava1::session::Session;
use ava1::wire::Message;

use crate::client::{call, read, reason, show, CallError, Client, Skipped, AWAY};
use crate::ns2_gen::{self, CardList, SaveClosed, SaveInfo, SaveList, SaveOpened, SaveRef};
use crate::transfer::{begin, cancel, in_use, open_download};
use crate::told::{self, Kept};
use crate::versions::{self, changes, intact, left_out, link, place, protect, remove, Change, Entry, Item, Unread, Version, RECORD, UNFINISHED};
use crate::{names, Res};

/// At the top of the card and not the person's: the console's own encrypted folder, and what Windows leaves.
pub(crate) const NOT_OURS: [&str; 2] = ["Nintendo", "System Volume Information"];

pub struct Outcome {
    /// The new version's name; none when nothing changed since the last one.
    pub made: Option<String>,
    pub last: Option<String>,
    pub changes: Vec<Change>,
    /// Copies of games that were left out: how many, and their bytes.
    pub left_out: (usize, u64),
    /// Saves with entries that nobody can read, and how many.
    pub too_deep: Vec<(String, u32)>,
    /// What this version does not have, or has only as an older copy.
    pub problems: Vec<String>,
    /// The items among them whose copy is not what the console has now.
    pub unread: Vec<Unread>,
}

enum Stop {
    /// The console went away: worth trying again.
    Away(String),
    /// The console will not give this one.
    Refused(String),
    Failed(String),
}
impl From<SendError> for Stop {
    fn from(e: SendError) -> Self {
        match e {
            SendError::Disconnected(m) => Stop::Away(m),
            SendError::Refused { status, message } => Stop::Refused(reason(status, message)),
            e => Stop::Failed(e.to_string()),
        }
    }
}
impl From<CallError> for Stop {
    fn from(e: CallError) -> Self {
        match e {
            CallError::Away(m) => Stop::Away(m),
            CallError::Refused(_, m) => Stop::Refused(m),
        }
    }
}
impl From<io::Error> for Stop {
    fn from(e: io::Error) -> Self {
        Stop::Failed(e.to_string())
    }
}

/// A `LocalSink` for a download that leaves files out. AVA1 takes a list of files not to send only from a
/// relay (`transient_relay`), which has them elsewhere; here they are in an earlier version. It then trusts
/// that list and not its journal, so `resumed` reads the journal of an interrupted download into the list.
struct Skipping(LocalSink);
#[rustfmt::skip]
impl Sink for Skipping {
    fn transient_relay(&self) -> bool { true }
    fn prepare(&self, m: &Manifest) -> io::Result<()> { self.0.prepare(m) }
    fn check(&self, m: &Manifest) -> io::Result<()> { self.0.check(m) }
    fn write_at(&self, id: u32, off: u64, d: &[u8]) -> io::Result<()> { self.0.write_at(id, off, d) }
    fn write_whole(&self, id: u32, d: &[u8]) -> io::Result<()> { self.0.write_whole(id, d) }
    fn write_whole_root(&self, id: u32, r: &[u8; 32], d: &[u8]) -> io::Result<()> { self.0.write_whole_root(id, r, d) }
    fn sync(&self, ids: &[u32]) -> io::Result<()> { self.0.sync(ids) }
    fn enable_log(&self, dir: &Path) { self.0.enable_log(dir) }
    fn sync_batch(&self, s: &[u32], l: &[u32]) -> io::Result<Vec<LoggedGroup>> { self.0.sync_batch(s, l) }
    fn batch_journaled(&self, g: &[LoggedGroup]) { self.0.batch_journaled(g) }
    fn unswept(&self) -> usize { self.0.unswept() }
    fn log_pressure(&self) -> bool { self.0.log_pressure() }
    fn sweep(&self, force: bool) -> io::Result<Vec<u32>> { self.0.sweep(force) }
    fn sweep_journaled(&self, ids: &[u32]) { self.0.sweep_journaled(ids) }
    fn recover_log(&self, st: &State) -> io::Result<Vec<u32>> { self.0.recover_log(st) }
    fn log_cleanup(&self) { self.0.log_cleanup() }
    fn missing(&self, done: &BTreeSet<u32>) -> Vec<u32> { self.0.missing(done) }
    fn read_at(&self, id: u32, off: u64, b: &mut [u8]) -> io::Result<usize> { self.0.read_at(id, off, b) }
    fn commit(&self, id: u32) -> io::Result<()> { self.0.commit(id) }
    fn sync_committed(&self, ids: &[u32]) -> io::Result<()> { self.0.sync_committed(ids) }
    fn finish(&self) -> io::Result<()> { self.0.finish() }
    fn resume_key(&self) -> Option<(String, bool)> { self.0.resume_key() }
    fn discard_staged(&self) -> io::Result<()> { self.0.discard_staged() }
    fn resume_staged(&self, journaled: bool, all_done: bool) { self.0.resume_staged(journaled, all_done) }
    fn untouched(&self, id: u32) -> bool { self.0.untouched(id) }
    fn position(&self, d: &BTreeSet<u32>, p: &std::collections::BTreeMap<u32, RangeSet>) -> io::Result<()> { self.0.position(d, p) }
}

pub(crate) fn part(p: &Path) -> PathBuf {
    let mut s = p.as_os_str().to_owned();
    s.push(".ava-part"); // where a LocalSink builds a new folder or a single file
    s.into()
}
/// Waits until nothing writes for the downloads in `jobs` any more. One whose backup was stopped, or lost the
/// console, may still be writing its last files, and AVA1 holds the lock in its job's folder until it is done.
/// Whoever deletes what it left must wait for that: a file could appear there meanwhile, or come back later.
async fn quiet(jobs: PathBuf) {
    let wait = move || {
        for job in std::fs::read_dir(jobs).into_iter().flatten().flatten() {
            // Without the file, or on a drive that has no locks, there is nothing to wait for.
            if let Ok(f) = std::fs::File::options().write(true).open(job.path().join("run.lock")) {
                let _ = f.lock();
            }
        }
    };
    let _ = tokio::task::spawn_blocking(wait).await;
}
/// What an interrupted download of the same files left in `part`: whole files, and pieces of big ones.
pub(crate) fn resumed(job: &Path, part: &Path, single: bool, m: &Manifest) -> Need {
    let mut st = State::default();
    if let Ok(records) = Journal::read(job) {
        records.iter().for_each(|r| st.apply(r));
    }
    if !st.open.as_ref().is_some_and(|o| o.manifest_hash == m.hash()) {
        return Need::default();
    }
    let there = |id: &u32| {
        let Some(e) = m.entry(*id) else { return false };
        let at = if single { part.to_path_buf() } else { part.join(&e.path) };
        std::fs::symlink_metadata(at).is_ok_and(|md| md.is_file() && (!st.done.contains(id) || md.len() == e.size))
    };
    Need {
        done: st.done.iter().copied().filter(&there).collect(),
        partial: st.ranges.iter().filter(|(id, _)| !st.done.contains(id) && there(id)).map(|(id, r)| (*id, r.clone())).collect(),
        held: 0,
    }
}
pub(crate) fn hash(p: &Path) -> io::Result<String> {
    let mut h = blake3::Hasher::new();
    h.update_reader(std::fs::File::open(p)?)?;
    Ok(h.finalize().to_hex().to_string())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Save,
    Folder,
    File,
}

struct Got {
    files: Vec<Entry>,
    left_out: Vec<Entry>,
    /// Written to while they were read: the copies may be part old, part new.
    mixed: Vec<String>,
    /// Open in a program on the console, and here as the copy from before.
    older: Vec<String>,
    /// Open in a program on the console, and never copied.
    unread: Vec<String>,
}

/// An earlier copy of an item: where it is, and its record.
type Earlier = Option<(PathBuf, Item)>;

/// The same item again without asking the console. None: some of it is not there any more.
fn reuse(prev: &Earlier, dest: &Path) -> io::Result<Option<Vec<Entry>>> {
    let Some((dir, item)) = prev else { return Ok(None) };
    if !item.files.iter().all(|f| intact(&place(dir, &f.path), f)) {
        return Ok(None);
    }
    std::fs::create_dir_all(if item.files.first().is_some_and(|f| f.path.is_empty()) { dest.parent().unwrap() } else { dest })?;
    for f in &item.files {
        let to = place(dest, &f.path);
        if f.hash.is_some() {
            link(&place(dir, &f.path), &to)?;
        } else {
            std::fs::create_dir_all(&to)?;
        }
    }
    Ok(Some(item.files.clone()))
}

struct Run<'a> {
    client: &'a Client,
    /// The version being made.
    work: PathBuf,
    root: &'a Path,
    last: Option<&'a Version>,
    now: Version,
    /// Items settled by this run; the rest of `now` is from one that was interrupted.
    settled: HashSet<String>,
    problems: Vec<String>,
    /// Items whose copy in `now` is not what the console has now, or is not there.
    unread: Vec<Unread>,
    progress: Arc<Progress>,
    skipped: Arc<Skipped>,
    /// The console's saves, by their item.
    on_console: Vec<(String, u64, u64)>,
    /// The downloads this run has begun.
    begun: Mutex<HashSet<[u8; 16]>>,
}

impl Run<'_> {
    /// What to compare an item with: an interrupted run's copy, else the last version's. An interrupted
    /// run's copy is moved out of the way first, because the new one goes to the same place.
    fn earlier(&self, id: &str) -> io::Result<Earlier> {
        let aside = self.work.join(".again");
        remove(&aside)?;
        if let Some(i) = self.now.item(id) {
            let dir = self.work.join(&i.folder);
            if std::fs::symlink_metadata(&dir).is_ok() {
                std::fs::rename(&dir, &aside)?;
                return Ok(Some((aside, i.clone())));
            }
        }
        Ok(self.last_copy(id))
    }
    fn last_copy(&self, id: &str) -> Earlier {
        self.last.and_then(|v| v.item(id).map(|i| (self.root.join(&v.name).join(&i.folder), i.clone())))
    }

    fn settle(&mut self, item: Item) -> io::Result<()> {
        self.settled.insert(item.id.clone());
        match self.now.items.iter_mut().find(|i| i.id == item.id) {
            Some(i) => *i = item,
            None => self.now.items.push(item),
        }
        self.now.save(&self.work)?;
        remove(&self.work.join(".again"))
    }

    /// Forgets the items an interrupted run had and this one leaves out, and their files.
    fn drop_items(&mut self, going: impl Fn(&Item) -> bool) -> io::Result<()> {
        for i in self.now.items.iter().filter(|i| going(i)) {
            remove(&self.work.join(&i.folder))?;
        }
        self.now.items.retain(|i| !going(i));
        Ok(())
    }

    /// The same id for the same place, so that a download that stopped goes on. Another computer has its own, and so has
    /// each state of a save: its files have no dates, so nothing else tells an old piece from a new one.
    fn job(&self, s: &Session, src: &str, commit: Option<u64>) -> [u8; 16] {
        let (me, console) = (ava1::hex::encode(&self.client.me.public()), ava1::hex::encode(&s.peer_key()));
        let state = commit.map(|n| format!(" as of {n}")).unwrap_or_default();
        blake3::hash(format!("backup {me} {console} {src}{state}").as_bytes()).as_bytes()[..16].try_into().unwrap()
    }

    /// Downloads `src` from the console into `dest`, except what `prev` has. `commit`: which state of a save it is.
    async fn fetch(&self, s: &Session, src: &str, kind: Kind, commit: Option<u64>, dest: &Path, prev: &Earlier) -> Result<Got, Stop> {
        let before = self.last_copy(&format!("setup:{src}"));
        let (single, save) = (kind == Kind::File, kind == Kind::Save);
        let flags = if single { gen::JF_SINGLE_FILE } else { 0 };
        let credit = 32 << 20;
        let id = self.job(s, src, commit);
        let note = self.work.join(".jobs/running");
        let begun = self.begun.lock().unwrap().contains(&id);
        if !begun {
            begin(s, id, src, flags, &note).await?;
            self.begun.lock().unwrap().insert(id);
        }
        let (mut job, m) = open_download(s, id, src, flags, credit).await?;
        // Before a byte is written: one name it cannot store must cost this item, not the backup.
        let top = part(dest).file_name().unwrap_or_default().to_string_lossy().into_owned();
        let all = || m.entries.iter().map(|e| e.path.as_str()).filter(|_| !single);
        let no = std::iter::once(top.as_str()).chain(all()).find_map(|p| names::unstorable(p, cfg!(windows)));
        let twice = || names::clash(all()).map(|(a, b)| format!("{a:?} and {b:?} would be one file on this computer"));
        if let Some(why) = no.or_else(|| twice().filter(|_| cfg!(any(windows, target_os = "macos")))) {
            return Err(Stop::Refused(why));
        }
        let name = |p: &str| if single { String::new() } else { p.to_string() };
        let old: HashMap<&str, &Entry> = prev.iter().flat_map(|(_, i)| &i.files).map(|f| (f.path.as_str(), f)).collect();
        let had = |e: &ava1::manifest::Entry| {
            let (dir, _) = prev.as_ref()?;
            let f = *old.get(name(&e.path).as_str())?;
            // Not for a save: it was opened because it changed, and dates in there prove nothing.
            let same = !save && f.hash.is_some() && f.size == e.size && f.mtime == e.mtime && e.mtime != 0;
            (same && intact(&place(dir, &f.path), f)).then_some(f)
        };
        let is_note = |p: &str| versions::is_note(&format!("{src}/{p}"));
        let (mut have, mut left, mut open) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
        for (i, e) in m.entries.iter().enumerate().filter(|(_, e)| e.kind == gen::ENTRY_FILE) {
            // Whatever is in a save belongs to it.
            if in_use(e) && !is_note(&e.path) {
                open.insert(i as u32);
            } else if !save && (left_out(&e.path, e.size) || is_note(&e.path)) {
                left.insert(i as u32);
            } else if had(e).is_some() {
                have.insert(i as u32);
            }
        }
        let not_sent = || have.iter().chain(&left).filter_map(|i| m.entry(*i));
        self.skipped.files.store(not_sent().count() as u64, Relaxed);
        self.skipped.bytes.store(not_sent().map(|e| e.size).sum(), Relaxed);
        let jobs_dir = self.work.join(".jobs");
        let (job_dir, coming) = (job_dir(&jobs_dir, &id), part(dest));
        // The connection can break when everything has arrived and is in its place, and only the end of the job is
        // missing. Then there is nothing to download any more.
        let skipped = |i: &u32| have.contains(i) || left.contains(i) || open.contains(i);
        let complete = dest.exists() && !coming.exists() && !(save && commit.is_none()) && {
            let there = resumed(&job_dir, dest, single, &m).done;
            let mut files = m.entries.iter().enumerate().filter(|(_, e)| e.kind == gen::ENTRY_FILE).map(|(i, _)| i as u32);
            job_dir.exists() && files.all(|i| there.contains(&i) || skipped(&i))
        };
        let ended = if complete {
            cancel(job).await;
            Ok(())
        } else {
            remove(dest)?; // only ever a leftover: an item in the record was moved aside
            if let Some(p) = dest.parent() {
                std::fs::create_dir_all(p)?;
            }
            std::fs::create_dir_all(&jobs_dir)?;
            if save && (commit.is_none() || !job_dir.exists()) {
                // What an interrupted run left may be from before the game saved again.
                remove(&coming)?;
            }
            if !coming.exists() {
                // Notes about files that are not there: with them, these would begin anew after every break.
                remove(&job_dir)?;
            }
            let mut need = resumed(&job_dir, &coming, single, &m);
            need.done.extend(have.iter().chain(&left).chain(&open));
            // Without the pack log a file is on the disk before the journal says so, as `resumed` needs it.
            let sink = Arc::new(Skipping(LocalSink::new(dest.into(), single).with_log(false, PackOpts::default())));
            let o = RecvOptions {
                credit,
                flags,
                jobs_dir,
                ordered: false,
                progress: self.progress.clone(),
                cancel: Arc::default(),
                progress_deadline: None,
            };
            download_run(&mut job, m.clone(), Some(need), sink, o).await.map(|_| ())
        };
        #[cfg(test)]
        let ended = match tests::the_end_gets_lost(&self.client.state) {
            true if ended.is_ok() => Err(SendError::Disconnected("the last word got lost".into())),
            _ => ended,
        };
        quiet(self.work.join(".jobs")).await;
        ended?;
        remove(&note)?;
        if !save {
            remove(&job_dir)?; // of a save, once it is closed: until then it may have to be found complete once more
        }
        let changed = std::mem::take(&mut *self.progress.changed_files.lock().unwrap());
        tokio::task::block_in_place(|| {
            let mut got = Got { files: vec![], left_out: vec![], mixed: vec![], older: vec![], unread: vec![] };
            for (i, e) in m.entries.iter().enumerate() {
                let path = name(&e.path);
                if left.contains(&(i as u32)) {
                    if is_note(&path) {
                        continue;
                    }
                    got.left_out.push(Entry { path, size: e.size, mtime: e.mtime, hash: None });
                    continue;
                }
                let at = place(dest, &path);
                if open.contains(&(i as u32)) {
                    // An interrupted run may not have it, and the last version may.
                    let copy = prev.iter().chain(&before).find_map(|(dir, item)| {
                        let f = item.files.iter().find(|f| f.path == path && f.hash.is_some())?;
                        Some((place(dir, &path), f)).filter(|(p, f)| intact(p, f))
                    });
                    if let Some((copy, f)) = copy {
                        link(&copy, &at)?;
                        got.files.push(f.clone());
                        got.older.push(path);
                    } else {
                        got.unread.push(path);
                    }
                    continue;
                }
                let (mut hashed, mut mtime) = (None, e.mtime);
                if changed.contains(&e.path) && !have.contains(&(i as u32)) {
                    mtime = 0; // no date is the same as this one: the next backup copies it again
                    got.mixed.push(e.path.clone());
                }
                if e.kind == gen::ENTRY_FILE {
                    let mut kept = old.get(path.as_str()).copied().filter(|f| f.hash.is_some() && f.size == e.size);
                    if !have.contains(&(i as u32)) {
                        let h = hash(&at)?;
                        // A new date and the old contents: share the file all the same.
                        kept = kept.filter(|f| f.hash.as_ref() == Some(&h));
                        hashed = Some(h);
                    }
                    match (kept, prev) {
                        (Some(f), Some((dir, _))) if intact(&place(dir, &f.path), f) => {
                            remove(&at)?;
                            link(&place(dir, &f.path), &at)?;
                            hashed = f.hash.clone();
                        }
                        _ => protect(&at)?,
                    }
                }
                got.files.push(Entry { path, size: e.size, mtime, hash: hashed });
            }
            Ok(got)
        })
    }

    /// Everything on the card but `NOT_OURS`: homebrew keeps its things in folders of its own at the top, so
    /// a list of the known ones would miss some.
    async fn setup(&mut self, s: &Session) -> Result<(), Stop> {
        let mut card: CardList = read(&call(s, ns2_gen::METHOD_CARD_LIST, &[]).await?)?;
        let is = |list: &[String], n: &str| list.iter().any(|x| x.eq_ignore_ascii_case(n));
        card.entries.retain(|e| !is(&NOT_OURS.map(String::from), &e.name) && !is(&self.now.without, &e.name));
        card.entries.sort_by(|a, b| a.name.cmp(&b.name));
        self.drop_items(|i| i.id.starts_with("setup:") && !card.entries.iter().any(|e| i.name[1..] == e.name))?;
        for e in card.entries {
            let src = format!("/{}", e.name);
            // It becomes a folder here: one name, and not a way out of the backup.
            if matches!(e.name.as_str(), "" | "." | "..") || e.name.contains(['/', '\\', '\0']) {
                self.problems.push(format!("{:?} is not in this backup: that is no name for a file", e.name));
                continue;
            }
            let item = Item { id: format!("setup:{src}"), name: src.clone(), folder: format!("setup{src}"), ..Item::default() };
            if self.settled.contains(&item.id) {
                continue;
            }
            let prev = self.earlier(&item.id)?;
            let kind = if e.folder == 0 { Kind::File } else { Kind::Folder };
            let mut got = self.fetch(s, &src, kind, None, &self.work.join(&item.folder), &prev).await;
            if let Err(Stop::Refused(why)) = &mut got {
                if why.starts_with("cannot read /") {
                    why.push_str(" (a program that is open on the console may be using a file in it)");
                }
            }
            self.take(item, got, &prev)?;
        }
        Ok(())
    }

    /// Settles an item with what was fetched. One that cannot be read must not cost the others, nor its own
    /// last copy.
    fn take(&mut self, mut item: Item, got: Result<Got, Stop>, prev: &Earlier) -> Result<(), Stop> {
        let why = match got {
            Ok(g) => {
                (item.files, item.left_out) = (g.files, g.left_out);
                if !g.mixed.is_empty() {
                    item.commit = None; // the next backup opens the save again
                    let why = format!("these files changed meanwhile and may be part old, part new: {}", names::some(&g.mixed));
                    self.problems.push(format!("{} is copied, but {why}", item.name));
                    self.unread.push(Unread { id: item.id.clone(), name: item.name.clone(), why });
                }
                let why = "a program on the console has it open";
                let one = |p: &String| Unread { id: format!("{}/{p}", item.id), name: format!("{}/{p}", item.name), why: why.into() };
                for f in g.older.iter().map(one) {
                    self.problems.push(format!("{} is the copy from before: {why}", f.name));
                    self.unread.push(f);
                }
                if !g.older.is_empty() {
                    item.old_because = Some(format!("only {}, which a program on the console had open", names::some(&g.older)));
                }
                for f in g.unread.iter().map(one) {
                    self.problems.push(format!("{} is not in this backup: {why}", f.name));
                    self.unread.push(f.clone());
                    self.now.missing.push(f);
                }
                return Ok(self.settle(item)?);
            }
            Err(Stop::Refused(why)) => why,
            Err(e) => return Err(e),
        };
        let dest = self.work.join(&item.folder);
        remove(&dest)?;
        remove(&part(&dest))?;
        let unread = Unread { id: item.id.clone(), name: item.name.clone(), why: why.clone() };
        self.unread.push(unread.clone());
        let Some(files) = reuse(prev, &dest)? else {
            self.problems.push(format!("{} is not in this backup: {why}", item.name));
            self.now.items.retain(|i| i.id != item.id);
            self.now.missing.push(unread);
            self.settled.insert(item.id);
            return Ok(());
        };
        self.problems.push(format!("{} is the copy from before: {why}", item.name));
        // The commit number of the copy, not of the save: the next backup must try again.
        let old = prev.as_ref().map(|(_, p)| p.clone()).unwrap_or_default();
        Ok(self.settle(Item { id: item.id, name: item.name, folder: item.folder, files, old_because: Some(why), ..old })?)
    }

    async fn saves(&mut self, s: &Session) -> Result<(), Stop> {
        let list: SaveList = read(&call(s, ns2_gen::METHOD_SAVE_LIST, &[]).await?)?;
        let planned = plan(&list.saves);
        let title = |id| list.saves.iter().find(|s| s.save_id == id).map_or(0, |s| s.title_id);
        self.on_console = planned.iter().map(|(i, id)| (i.id.clone(), *id, title(*id))).collect();
        self.drop_items(|i| i.id.starts_with("save:") && !planned.iter().any(|(p, _)| p.id == i.id))?;
        for (mut item, save_id) in planned {
            if self.settled.contains(&item.id) {
                continue;
            }
            let prev = self.earlier(&item.id)?;
            let dest = self.work.join(&item.folder);
            let same = item.commit.is_some() && prev.as_ref().is_some_and(|(_, p)| p.commit == item.commit);
            if same {
                remove(&dest)?;
                if let Some(files) = reuse(&prev, &dest)? {
                    item.files = files;
                    item.too_deep = prev.as_ref().map_or(0, |(_, p)| p.too_deep);
                    self.settle(item)?;
                    continue;
                }
                remove(&dest)?;
            }
            let body = SaveRef { save_id }.to_bytes().map_err(|e| Stop::Failed(e.to_string()))?;
            let got = match call(s, ns2_gen::METHOD_SAVE_OPEN, &body).await {
                Ok(r) => {
                    let o: SaveOpened = read(&r)?;
                    if part(&dest).exists() && item.commit.is_some() {
                        // To go on with that, it must be the same state still. From here on nobody can change it.
                        let now: SaveList = read(&call(s, ns2_gen::METHOD_SAVE_LIST, &[]).await?)?;
                        if let Some(i) = now.saves.iter().find(|i| i.save_id == save_id) {
                            (item.commit, item.saved_at) = (i.commit, i.saved_at);
                        }
                    }
                    let r = self.fetch(s, &o.root, Kind::Save, item.commit, &dest, &prev).await;
                    #[cfg(test)]
                    if r.is_ok() && tests::the_close_gets_lost(&self.client.state) {
                        return Err(Stop::Away("the close got lost".into()));
                    }
                    let c: SaveClosed = read(&call(s, ns2_gen::METHOD_SAVE_CLOSE, &body).await?)?;
                    item.too_deep = c.too_deep;
                    if r.is_ok() {
                        remove(&job_dir(&self.work.join(".jobs"), &self.job(s, &o.root, item.commit)))?;
                    }
                    r
                }
                Err(e) => Err(e.into()),
            };
            self.take(item, got, &prev)?;
        }
        Ok(())
    }

    async fn everything(&mut self, s: &Session) -> Result<(), Stop> {
        self.saves(s).await?; // the part that cannot be downloaded again anywhere
        self.setup(s).await
    }
}

/// A name that every system takes as a folder's.
fn folder_name(s: &str) -> String {
    let s: String = s.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { '_' } else { c }).collect();
    s.trim_start().trim_start_matches('.').trim_end_matches(['.', ' ']).to_string()
}

/// Where each save goes: `saves/<user>/<title id>`, the title id's folder as Hozon and emulators have it.
pub(crate) fn plan(saves: &[SaveInfo]) -> Vec<(Item, u64)> {
    let user = |s: &SaveInfo| match folder_name(&s.user) {
        _ if s.kind == ns2_gen::SAVE_CONSOLE => "Console".to_string(),
        n if n.is_empty() => "User".into(),
        n => n,
    };
    let owners: HashSet<(String, [u8; 16])> = saves.iter().map(|s| (user(s).to_lowercase(), s.user_id)).collect();
    let mut taken = HashSet::new();
    let mut out: Vec<(Item, u64)> = saves
        .iter()
        .map(|s| {
            let who = ava1::hex::encode(&s.user_id);
            let mut dir = user(s);
            if owners.iter().filter(|(n, _)| *n == dir.to_lowercase()).count() > 1 {
                dir = format!("{dir} {}", &who[..8]); // two users with one name
            }
            let mut last = format!("{:016X}", s.title_id);
            let mut id = format!("save:{}:{who}:{last}", s.kind);
            if !taken.insert(id.clone()) {
                last = format!("{last}-{:x}", s.save_id);
                id = format!("{id}:{:x}", s.save_id);
            }
            let title = if s.title.is_empty() { &last } else { &s.title };
            let item = Item {
                id,
                name: format!("{title} ({})", user(s)),
                folder: format!("saves/{dir}/{last}"),
                commit: s.commit,
                saved_at: s.saved_at,
                ..Item::default()
            };
            (item, s.save_id)
        })
        .collect();
    out.sort_by(|a, b| a.0.folder.cmp(&b.0.folder));
    out
}

/// Removes what a download that was given up left where the items are.
fn leftovers(work: &Path, now: &Version) -> io::Result<()> {
    let names = |d: &Path| std::fs::read_dir(d).map_or_else(|_| vec![], |l| l.flatten().map(|e| e.path()).collect::<Vec<_>>());
    for p in names(&work.join("setup")).into_iter().chain(names(&work.join("saves")).iter().flat_map(|d| names(d))) {
        let part = p.file_name().is_some_and(|n| n.to_string_lossy().ends_with(".ava-part"));
        if part && !now.items.iter().any(|i| work.join(&i.folder) == p) {
            remove(&p)?;
        }
    }
    Ok(())
}

/// `without`: what to leave out at the top of the card, from now on; none: as last time.
pub async fn backup(c: &Client, root: &Path, without: Option<Vec<String>>) -> Res<Outcome> {
    let _console = c.hold().await?;
    make(c, root, without, false).await
}
/// The same without anybody having asked: old versions of this kind make room (`versions::thin`).
pub async fn backup_unasked(c: &Client, root: &Path, without: Option<Vec<String>>) -> Res<Outcome> {
    let _console = c.hold().await?;
    make(c, root, without, true).await
}

pub(crate) async fn make(c: &Client, root: &Path, without: Option<Vec<String>>, unasked: bool) -> Res<Outcome> {
    std::fs::create_dir_all(root)?;
    let lock = std::fs::File::create(root.join(".lock"))?;
    // A drive that has no locks says so with another error: then `hold` alone keeps two runs apart.
    if matches!(lock.try_lock(), Err(std::fs::TryLockError::WouldBlock)) {
        return Err(format!("another backup into {} is running", root.display()).into());
    }
    let s = c.paired().await?;
    let info = s.node_info().await?;
    let console = ava1::hex::encode(&s.peer_key());
    let (all, damaged) = versions::look(root)?;
    let last = all.last();
    let work = root.join(UNFINISHED);
    if last.is_some_and(|v| v.console != console) {
        return Err(format!("{} holds the backups of another console: choose another folder", root.display()).into());
    }
    let mut now = Version::new(console.clone(), info.name, info.firmware.unwrap_or_default());
    now.unasked = unasked;
    now.without = without.or_else(|| last.map(|v| v.without.clone())).unwrap_or_default();
    std::fs::create_dir_all(&work)?;
    quiet(work.join(".jobs")).await;
    match Version::load(&work) {
        Err(e) if e.kind() != io::ErrorKind::InvalidData => return Err(e.into()),
        Ok(Some(v)) if v.console == console => now.items = v.items,
        Ok(Some(_)) | Err(_) => {
            remove(&work)?;
            std::fs::create_dir_all(&work)?;
        }
        Ok(None) => {}
    }
    let mut run = Run {
        client: c,
        work,
        root,
        last,
        now,
        settled: HashSet::new(),
        problems: damaged.iter().map(|d| format!("The backup {d} cannot be used: its {RECORD} is damaged")).collect(),
        unread: vec![],
        progress: Arc::default(),
        skipped: Arc::default(),
        on_console: vec![],
        begun: Mutex::default(),
    };
    let shown = show(c, &run.progress, run.skipped.clone());
    let r = run.until_done(s).await;
    shown.abort();
    r?;

    let Run { work, mut now, problems, unread, on_console, .. } = run;
    let commit = |item: &str| now.item(item).filter(|i| i.old_because.is_none()).and_then(|i| i.commit);
    let kept: Vec<_> = on_console.iter().map(|(item, save_id, title_id)| Kept { save_id: *save_id, title_id: *title_id, commit: commit(item) }).collect();
    for hidden in [".again", ".jobs"] {
        remove(&work.join(hidden))?;
    }
    leftovers(&work, &now)?;
    let changes = changes(last, &now);
    let games = || now.items.iter().flat_map(|i| &i.left_out);
    let too_deep = now.items.iter().filter(|i| i.too_deep > 0).map(|i| (i.name.clone(), i.too_deep)).collect();
    let left_out = (games().count(), games().map(|f| f.size).sum());
    // The first one after an update of the system is a version also when no file changed: it marks the moment.
    if let (Some(last), true) = (last.filter(|l| now.updated(l).is_empty()), changes.is_empty()) {
        // Remember the new dates and commit numbers, or the same files would be fetched every time.
        let mut l = last.clone();
        for i in &mut l.items {
            // One that could not be read now is as it was: this version's own copy is no older than before.
            if let Some(n) = now.items.iter_mut().find(|n| n.id == i.id && n.old_because.is_none()) {
                let folder = std::mem::take(&mut i.folder);
                *i = Item { folder, ..n.clone() };
            }
        }
        l.without = now.without;
        l.unasked &= unasked; // the backup somebody asked for is this one: it stays
        l.save(&root.join(&last.name))?;
        remove(&work)?;
        told::after(c, root, &kept).await;
        return Ok(Outcome { made: None, last: Some(last.name.clone()), changes, left_out, too_deep, problems, unread });
    }
    let t = chrono::Local::now();
    now.made = t.timestamp();
    now.save(&work)?;
    let mut name = t.format("%Y-%m-%d %H.%M.%S").to_string();
    while root.join(&name).exists() {
        name.push('+');
    }
    std::fs::rename(&work, root.join(&name))?;
    #[cfg(unix)]
    std::fs::File::open(root)?.sync_all()?;
    if unasked {
        versions::thin(root, now.made)?;
    }
    told::after(c, root, &kept).await;
    Ok(Outcome { made: Some(name), last: last.map(|v| v.name.clone()), changes, left_out, too_deep, problems, unread })
}

impl Run<'_> {
    /// Goes on after the console went away, for as long as something still arrives now and then.
    async fn until_done(&mut self, first: Session) -> Res<()> {
        let mut session = Some(first);
        let (mut best, mut moved) = ((0, 0), Instant::now());
        loop {
            let why = match session.take() {
                Some(s) => {
                    let r = self.everything(&s).await;
                    s.close().await;
                    match r {
                        Ok(()) => return Ok(()),
                        Err(Stop::Away(why)) => why,
                        Err(Stop::Refused(m) | Stop::Failed(m)) => return Err(m.into()),
                    }
                }
                None => match self.client.session().await {
                    Ok(s) if s.pairing_pending() => return Err("the console no longer knows this computer".into()),
                    Ok(s) => {
                        session = Some(s);
                        continue;
                    }
                    Err(e) => e.to_string(),
                },
            };
            let at = (self.settled.len(), self.progress.bytes_durable.load(Relaxed));
            if at > best {
                (best, moved) = (at, Instant::now());
            }
            if moved.elapsed() > AWAY {
                return Err(format!("the console did not come back: {why}. Run the same command to go on").into());
            }
            self.client.line(format!("Waiting for the console: {why}"));
            tokio::time::sleep(Duration::from_secs(1)).await;
        }
    }
}

/// The records of a folder's finished versions, for `ns2 history`.
pub fn history(root: &Path) -> Res<Vec<Version>> {
    let all = versions::all(root)?;
    if all.is_empty() {
        return Err(format!("no backups in {} (a backup has a {RECORD})", root.display()).into());
    }
    Ok(all)
}

#[cfg(test)]
#[path = "backup_tests.rs"]
pub(crate) mod tests;
