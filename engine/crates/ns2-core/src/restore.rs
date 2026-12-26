//! `ns2 restore`: puts a part of a version back on the console.
//!
//! The order is what makes it safe: back up what is there now; send only what differs, to a place where it
//! changes nothing; the console asks the person in front of it; the console exchanges the files, all or none
//! (helper/source/swap.c); back up again and compare with what was asked for.
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ava1::manifest;
use ava1::session::Session;
use ava1::source::LocalSource;
use ava1::wire::Message;

use crate::backup::{hash, make, plan};
use crate::client::{call, mode, read, CallError, Client, Say, AWAY};
use crate::ns2_gen::{self, RestoreAsk, RestoreBegun, RestoreState, SaveList};
use crate::push::push;
use crate::versions::{is_note, link, place, remove, Entry, Item, Unread, Version};
use crate::Res;

/// Put back only when named, not along with the folder they are in: an older helper may not know how to go on,
/// and what kaiHEN notes is not the setup (`is_note`).
const ONLY_BY_NAME: [&str; 2] = ["/switch/ns2upload.nro", "/kaihen/plugins/ns2upload"];

pub struct Restored {
    pub what: String,
    pub written: usize,
    pub deleted: usize,
    /// The version that has what was there before.
    pub before: String,
}

/// `backups/2026-12-23 17.05.11/setup/switch/app` in its parts: the backup folder, the version, the rest.
fn locate(path: &Path) -> Res<(PathBuf, Version, String)> {
    let path = std::fs::canonicalize(path).map_err(|e| format!("{}: {e}", path.display()))?;
    for dir in path.ancestors() {
        if let Some(v) = Version::load(dir)? {
            let inside = path.strip_prefix(dir)?.components().map(|c| match c {
                Component::Normal(n) => n.to_str().ok_or("the path is not valid text"),
                _ => Err("the path is not valid"),
            });
            let root = dir.parent().ok_or("the version is not in a backup folder")?.to_path_buf();
            return Ok((root, v, inside.collect::<Result<Vec<_>, _>>()?.join("/")));
        }
    }
    Err(format!("{} is not in a backup made by ns2", path.display()).into())
}

/// One side of the comparison. The card ignores case, so the keys do; a save does not.
#[derive(Default)]
struct Side {
    exact: bool,
    files: BTreeMap<String, (String, Entry, PathBuf)>,
    folders: BTreeMap<String, String>,
    left_out: BTreeSet<String>,
}
impl Side {
    fn key(&self, p: &str) -> String {
        if self.exact { p.into() } else { p.to_lowercase() }
    }
    /// Adds an item whose top is `top` on the console ("" for a save).
    fn add(&mut self, item: &Item, dir: &Path, top: &str, chosen: &dyn Fn(&str) -> bool) {
        let at = |p: &str| if p.is_empty() { top.to_string() } else { format!("{top}/{p}") };
        if !item.files.iter().any(|f| f.path.is_empty()) && !top.is_empty() {
            self.folders.insert(self.key(top), top.into());
        }
        for f in &item.files {
            let p = at(&f.path);
            if f.hash.is_none() {
                self.folders.insert(self.key(&p), p);
            } else if chosen(&p) {
                self.files.insert(self.key(&p), (p, f.clone(), place(dir, &f.path)));
            }
        }
        self.left_out.extend(item.left_out.iter().map(|f| if self.exact { at(&f.path) } else { at(&f.path).to_lowercase() }));
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Step {
    Dir(String),
    /// The path on the console, and the file here.
    Put(String, PathBuf),
    Del(String),
    Rmdir(String),
}

/// What makes `now` like `want`, of the paths that are `chosen`.
fn steps(want: &Side, now: &Side, chosen: &dyn Fn(&str) -> bool) -> Res<Vec<Step>> {
    let (mut dirs, mut puts, mut out) = (BTreeMap::new(), vec![], vec![]);
    let mut need = |p: &str| {
        for (i, _) in p.match_indices('/').skip(1).chain([(p.len(), "")]) {
            if !now.folders.contains_key(&now.key(&p[..i])) {
                dirs.entry(now.key(&p[..i])).or_insert(p[..i].to_string());
            }
        }
    };
    for (key, (p, f, local)) in &want.files {
        if now.files.get(key).is_some_and(|(_, n, _)| n.hash == f.hash) {
            continue;
        }
        if now.folders.contains_key(key) {
            return Err(format!("{p} was a file in that version and is a folder now: move the folder away first").into());
        }
        if now.left_out.contains(key) {
            return Err(format!("{p} is a big file now, which backups leave out: it would be lost. Move it away first").into());
        }
        if let Some((parent, _)) = p.rsplit_once('/').filter(|(d, _)| !d.is_empty()) {
            need(parent);
        }
        puts.push(Step::Put(p.clone(), local.clone()));
    }
    for (_, p) in want.folders.iter().filter(|(_, p)| chosen(p)) {
        need(p);
    }
    if let Some(p) = dirs.keys().find(|k| now.files.contains_key(*k)) {
        return Err(format!("{p} was a folder in that version and is a file now: move the file away first").into());
    }
    out.extend(dirs.into_values().map(Step::Dir));
    // One the version left out is not gone from it: it was there.
    let gone = now.files.iter().filter(|(k, _)| !want.files.contains_key(*k) && !want.left_out.contains(*k));
    let mut dels: Vec<_> = gone.map(|(_, (p, ..))| Step::Del(p.clone())).collect();
    if now.exact {
        out.append(&mut dels); // a save has little room to spare
    }
    out.extend(puts);
    out.extend(dels);
    // Deepest first; one that still holds a file that was left out stays.
    // /config always holds the helper's own folder, which no backup shows.
    let goes = |k: &str, p: &str| !want.folders.contains_key(k) && chosen(p) && k != "/config";
    out.extend(now.folders.iter().rev().filter(|(k, p)| goes(k, p)).map(|(_, p)| Step::Rmdir(p.clone())));
    Ok(out)
}

/// The choice: a save by its id, or a path on the card.
enum Choice {
    Save(String),
    Card(String),
}

fn both(choice: &Choice, version: &Version, root: &Path) -> Res<Side> {
    let mut side = Side { exact: matches!(choice, Choice::Save(_)), ..Side::default() };
    let dir = |i: &Item| root.join(&version.name).join(&i.folder);
    match choice {
        Choice::Save(id) => {
            let i = version.item(id).ok_or("the console does not have this save now: start the game once, so that it makes one")?;
            side.add(i, &dir(i), "", &|_| true);
        }
        Choice::Card(s) => {
            for i in version.items.iter().filter(|i| i.id.starts_with("setup:")) {
                side.add(i, &dir(i), &i.name, &|p| chosen(s, p));
            }
        }
    }
    Ok(side)
}
/// `p` is `top` or in it; "" is the whole card.
fn within(p: &str, top: &str) -> bool {
    let (p, top) = (p.to_lowercase(), top.to_lowercase());
    p.strip_prefix(&top).is_some_and(|r| r.is_empty() || r.starts_with('/'))
}
fn chosen(top: &str, p: &str) -> bool {
    within(p, top) && (!is_note(p) || within(top, p)) && !ONLY_BY_NAME.iter().any(|n| within(p, n) && !within(top, n))
}

/// Why the backup just made does not have all of `choice` as it is on the console now.
fn unsure(choice: &Choice, unread: &[Unread]) -> Option<String> {
    let touches = |id: &str| match choice {
        Choice::Save(s) => s == id,
        Choice::Card(p) => id.strip_prefix("setup:").is_some_and(|i| within(p, i) || within(i, p)),
    };
    unread.iter().find(|u| touches(&u.id)).map(|u| format!("{}: {}", u.name, u.why))
}

/// Waits until the console has done it, or has not.
async fn wait(c: &Client, mut session: Option<Session>) -> Res<()> {
    let mut last = Instant::now();
    loop {
        let s = match session.take() {
            Some(s) => s,
            None => match c.session().await {
                Ok(s) => s,
                Err(e) if last.elapsed() > AWAY => return Err(format!("the console went away: {e}. Look there how it ended").into()),
                Err(_) => {
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    continue;
                }
            },
        };
        let r = match call(&s, ns2_gen::METHOD_RESTORE_STATE, &[]).await {
            Err(CallError::Away(_)) => continue,
            r => read::<RestoreState>(&r?)?,
        };
        last = Instant::now();
        match r.state {
            ns2_gen::RESTORE_DONE => {
                s.close().await;
                return Ok(());
            }
            ns2_gen::RESTORE_ASKING | ns2_gen::RESTORE_WORKING => {}
            ns2_gen::RESTORE_FAILED => return Err(format!("nothing was put back: {}", r.message).into()),
            _ => return Err("the helper on the console was closed before it was done; open it and look there".into()),
        }
        session = Some(s);
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
}

pub async fn restore(c: &Client, path: &Path) -> Res<Restored> {
    let (root, version, inside) = locate(path)?;
    let (choice, what) = match inside.split_once('/') {
        Some(("setup", p)) => (Choice::Card(format!("/{p}")), format!("/{p}")),
        None if inside == "setup" => (Choice::Card(String::new()), "The whole setup".into()),
        Some(("saves", _)) => {
            let item = version.items.iter().find(|i| i.folder == inside);
            let item = item.ok_or("a save is put back as a whole: name its folder, saves/<user>/<title id>")?;
            (Choice::Save(item.id.clone()), item.name.clone())
        }
        _ => return Err("name what to put back: setup, something in setup, or one save's folder".into()),
    };

    let _console = c.hold().await?;
    let session = c.paired().await?;
    if mode(&session).await?.background {
        return Err("open NS2Upload on the console first: putting something back needs a button there".into());
    }
    session.close().await;
    c.line("Backing up what is on the console now");
    let o = make(c, &root, None, false).await?;
    let before = o.made.or(o.last).ok_or("there is no backup")?;
    let mut now = Version::load(&root.join(&before))?.ok_or("the backup is not there")?;
    if now.console != version.console {
        return Err("that version is of another console".into());
    }
    if let Choice::Card(p) = &choice {
        let top = |v: &Version| v.without.iter().any(|w| p.is_empty() || within(p, &format!("/{w}")));
        if top(&now) || (p.is_empty() && !version.without.is_empty()) {
            return Err("some of it is left out of backups (--without), so what is there now would be lost".into());
        }
        // Without this, "not in that version" would look like "was not on the console", and be deleted there.
        if let Some(m) = version.missing.iter().find(|m| within(&m.name, p)) {
            return Err(format!("{} could not be read for that backup: put back the other folders one by one", m.name).into());
        }
    }
    if let Some(why) = unsure(&choice, &o.unread) {
        return Err(format!("what is there now could not all be backed up, so nothing is replaced: {why}").into());
    }
    let choose = |p: &str| match &choice {
        Choice::Save(_) => true,
        Choice::Card(top) => chosen(top, p),
    };
    let want = both(&choice, &version, &root)?;
    let todo = steps(&want, &both(&choice, &now, &root)?, &choose)?;
    let count = |f: fn(&Step) -> bool| todo.iter().filter(|s| f(s)).count();
    let done = Restored {
        what: what.clone(),
        written: count(|s| matches!(s, Step::Put(..))),
        deleted: count(|s| matches!(s, Step::Del(_))),
        before,
    };
    if todo.is_empty() {
        return Ok(done);
    }

    let s = c.paired().await?;
    let save = match &choice {
        Choice::Card(_) => None,
        Choice::Save(id) => {
            let list: SaveList = read(&call(&s, ns2_gen::METHOD_SAVE_LIST, &[]).await?)?;
            Some(plan(&list.saves).into_iter().find(|(i, _)| i.id == *id).ok_or("the console does not have this save now")?.1)
        }
    };
    let begun: RestoreBegun = read(&call(&s, ns2_gen::METHOD_RESTORE_BEGIN, &[]).await?)?;
    s.close().await;

    let staging = root.join(".restoring");
    remove(&staging)?;
    let r = send(c, &staging, &begun.root, &todo, save, &want).await;
    remove(&staging)?;
    r?;

    // The console dates what it writes with its own clock. That can be the second the file there now is from, and then
    // one of the same size would pass for it: without a date the next backup, the one below, reads it.
    let puts: BTreeSet<_> = todo.iter().filter(|s| matches!(s, Step::Put(..))).map(|s| step_path(s).to_lowercase()).collect();
    for i in now.items.iter_mut().filter(|i| i.id.starts_with("setup:")) {
        let top = i.name.clone();
        let at = |p: &str| if p.is_empty() { top.to_lowercase() } else { format!("{top}/{p}").to_lowercase() };
        i.files.iter_mut().filter(|f| puts.contains(&at(&f.path))).for_each(|f| f.mtime = 0);
    }
    now.save(&root.join(&done.before))?;

    let s = c.paired().await?;
    let ask = RestoreAsk { what: what.clone(), version: version.name.clone() }.to_bytes()?;
    call(&s, ns2_gen::METHOD_RESTORE_ASK, &ask).await?;
    (c.say)(Say::Button { what: what.clone(), version: version.name.clone(), written: done.written, deleted: done.deleted });
    wait(c, Some(s)).await?;

    c.line("Reading it back");
    let o = make(c, &root, None, false).await?;
    if let Some(why) = unsure(&choice, &o.unread) {
        return Err(format!("the console says it is done, but it could not be read back to check it: {why}").into());
    }
    let after = o.made.or(o.last).ok_or("there is no backup")?;
    let after = Version::load(&root.join(after))?.ok_or("the backup is not there")?;
    let is = both(&choice, &after, &root)?;
    // A folder may stay because of a file that was left out.
    let kept = |s: &Step| matches!(s, Step::Rmdir(p) if is.left_out.iter().any(|f| within(f, p)));
    if let Some(s) = steps(&want, &is, &choose)?.iter().find(|s| !kept(s)) {
        return Err(format!("the console says it is done, but it is not as it was: {s:?}").into());
    }
    Ok(done)
}

/// Uploads the plan (helper/source/swap.h) and its files.
async fn send(c: &Client, staging: &Path, to: &str, todo: &[Step], save: Option<u64>, want: &Side) -> Res<()> {
    let mut text = String::from("ns2-restore 1\n");
    if let Some(id) = save {
        writeln!(text, "save {id:016x}")?;
    }
    std::fs::create_dir_all(staging.join("files"))?;
    for (n, step) in todo.iter().enumerate() {
        match step {
            Step::Dir(p) => writeln!(text, "dir {p}")?,
            Step::Del(p) => writeln!(text, "del {p}")?,
            Step::Rmdir(p) => writeln!(text, "rmdir {p}")?,
            Step::Put(p, local) => {
                if hash(local).ok() != want.files[&want.key(p)].1.hash {
                    return Err(format!("{} is not what was backed up: it was changed or damaged here", local.display()).into());
                }
                link(local, &staging.join(format!("files/{n}")))?;
                writeln!(text, "put {n} {p}")?;
            }
        }
        if step_path(step).contains('\n') {
            return Err("a name with a line break cannot be put back".into());
        }
    }
    std::fs::write(staging.join("plan"), text)?;
    let source = LocalSource::new(staging.into());
    let files = Arc::new(manifest::walk(&source, &|_: &str| false)?);
    push(c, Arc::new(source), files, to, ava1::keys::random_bytes()?, false).await?;
    Ok(())
}
fn step_path(s: &Step) -> &str {
    match s {
        Step::Dir(p) | Step::Put(p, _) | Step::Del(p) | Step::Rmdir(p) => p,
    }
}

#[cfg(test)]
#[path = "restore_tests.rs"]
mod tests;
