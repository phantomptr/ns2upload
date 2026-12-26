//! The backups on this computer: one plain folder per version, with `backup.json` beside the files. A file
//! that did not change is one file on the disk that several versions name (a hard link), so a version costs
//! only what is new in it, and any file manager can open every one.
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const RECORD: &str = "backup.json";
/// The version being made. It gets its name only when it is whole.
pub const UNFINISHED: &str = ".unfinished";
const FORMAT: u32 = 1;

/// One file or folder of an item.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Entry {
    /// Inside the item's folder; empty for an item that is a single file.
    pub path: String,
    #[serde(default)]
    pub size: u64,
    /// The console's own date for it, in seconds since 1970; 0 when it gave none (saves have none).
    #[serde(default)]
    pub mtime: u64,
    /// BLAKE3 of the contents; none for a folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,
}

/// One thing that is backed up as a whole: a save, or a folder of the homebrew setup.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Item {
    /// The same in every version, whatever a user or a game is called.
    pub id: String,
    /// For people: "Zelda (Anna)".
    pub name: String,
    /// Inside the version, with `/`.
    pub folder: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved_at: Option<u64>,
    /// Why this is an older copy: the console would not give the current one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old_because: Option<String>,
    pub files: Vec<Entry>,
    /// Files the console has and this backup, on purpose, has not.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub left_out: Vec<Entry>,
    /// Entries nobody can read: their paths are longer than the console lets a program open.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub too_deep: u32,
}
fn is_zero(n: &u32) -> bool {
    *n == 0
}

impl Item {
    pub fn bytes(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }
}

/// An item the console would not give.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Unread {
    pub id: String,
    pub name: String,
    pub why: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Version {
    pub format: u32,
    /// The console's key: a folder holds the backups of one console.
    pub console: String,
    pub console_name: String,
    pub firmware: String,
    /// Seconds since 1970.
    pub made: i64,
    pub items: Vec<Item>,
    /// Folders and files at the top of the card that the person asked to leave out; the next backup asks nothing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub without: Vec<String>,
    /// What was on the console and could not be read, with no copy from before either. Not the same as not there.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub missing: Vec<Unread>,
    /// Nobody asked for it: `thin` may remove it when it is old.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unasked: bool,
    /// Its folder's name; not in the record, because people may rename it.
    #[serde(skip)]
    pub name: String,
    /// kaiHEN's version, from its own file in this backup; empty when it is not in there.
    #[serde(skip)]
    pub kaihen: String,
}

impl Version {
    pub fn new(console: String, console_name: String, firmware: String) -> Self {
        Self { format: FORMAT, console, console_name, firmware, made: 0, items: vec![], without: vec![], missing: vec![], unasked: false, name: String::new(), kaihen: String::new() }
    }
    pub fn item(&self, id: &str) -> Option<&Item> {
        self.items.iter().find(|i| i.id == id)
    }
    pub fn load(dir: &Path) -> io::Result<Option<Self>> {
        let text = match std::fs::read(dir.join(RECORD)) {
            Err(e) if matches!(e.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => return Ok(None),
            r => r?,
        };
        let bad = |kind, e: String| io::Error::new(kind, format!("{}: {e}", dir.join(RECORD).display()));
        let mut v: Self = serde_json::from_slice(&text).map_err(|e| bad(io::ErrorKind::InvalidData, e.to_string()))?;
        if v.format != FORMAT {
            return Err(bad(io::ErrorKind::Unsupported, "made by a newer NS2Upload".into()));
        }
        v.name = dir.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let about = std::fs::read(dir.join("setup/kaihen/system.json")).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok());
        v.kaihen = about.and_then(|a| a["version"].as_str().map(|s| s.chars().take(40).collect())).unwrap_or_default();
        Ok(Some(v))
    }
    /// What was updated between `old` and this one: ("System", "23.0.1", "23.1.0"). What is not known is no update.
    pub fn updated(&self, old: &Version) -> Vec<(&'static str, String, String)> {
        let both = [("System", &old.firmware, &self.firmware), ("kaiHEN", &old.kaihen, &self.kaihen)];
        let known = |s: &str| !s.is_empty() && s != "unknown";
        both.into_iter().filter(|(_, a, b)| a != b && known(a) && known(b)).map(|(what, a, b)| (what, a.clone(), b.clone())).collect()
    }
    /// Whole or not at all.
    pub fn save(&self, dir: &Path) -> io::Result<()> {
        let tmp = dir.join(format!("{RECORD}.new"));
        let mut f = std::fs::File::create(&tmp)?;
        io::Write::write_all(&mut f, &serde_json::to_vec_pretty(self)?)?;
        f.sync_all()?; // with the file open for writing: Windows refuses it otherwise
        drop(f);
        std::fs::rename(&tmp, dir.join(RECORD))
    }
}

/// Removes a file or a folder, if it is there.
pub(crate) fn remove(p: &Path) -> io::Result<()> {
    let go = || match std::fs::symlink_metadata(p)? {
        m if m.is_dir() => std::fs::remove_dir_all(p),
        _ => std::fs::remove_file(p),
    };
    let r = match go() {
        // On a FAT32 or exFAT drive Windows does not delete a file that is `protect`ed.
        Err(e) if cfg!(windows) && e.kind() == io::ErrorKind::PermissionDenied => unprotect(p).and_then(|()| go()),
        r => r,
    };
    match r {
        // A name that cannot be is not there either.
        Err(e) if matches!(e.kind(), io::ErrorKind::NotFound | io::ErrorKind::InvalidFilename) => Ok(()),
        r => r,
    }
}
#[allow(clippy::permissions_set_readonly_false)] // only ever done on Windows
fn unprotect(p: &Path) -> io::Result<()> {
    let m = std::fs::symlink_metadata(p)?;
    if m.is_dir() {
        return std::fs::read_dir(p)?.try_for_each(|e| unprotect(&e?.path()));
    }
    let mut may = m.permissions();
    may.set_readonly(false);
    std::fs::set_permissions(p, may)
}

/// Every finished version in `root`, oldest first.
pub fn all(root: &Path) -> io::Result<Vec<Version>> {
    Ok(look(root)?.0)
}
/// The same, and the names of those whose record is damaged: they must not keep the others from being used.
pub fn look(root: &Path) -> io::Result<(Vec<Version>, Vec<String>)> {
    let (mut found, mut damaged) = (vec![], vec![]);
    for e in std::fs::read_dir(root)? {
        let e = e?;
        if e.file_type()?.is_dir() && !e.file_name().as_encoded_bytes().starts_with(b".") {
            match Version::load(&e.path()) {
                Err(why) if why.kind() == io::ErrorKind::InvalidData => damaged.push(e.file_name().to_string_lossy().into_owned()),
                v => found.extend(v?),
            }
        }
    }
    found.sort_by(|a, b| (a.made, &a.name).cmp(&(b.made, &b.name)));
    damaged.sort();
    Ok((found, damaged))
}

const DAY: i64 = 24 * 60 * 60;
/// Which automatic versions have been replaced by later ones: all of the last week stay, then the last one of each
/// day, after two months the last one of each month. One that somebody asked for always stays, and so do the newest and
/// the last one before each update of the system or kaiHEN: that is the one to go back to.
fn surplus(all: &[Version], now: i64) -> Vec<&Version> {
    let mut seen = std::collections::HashSet::new();
    let mut first_of_its_time = |v: &Version| {
        let t = chrono::DateTime::from_timestamp(v.made, 0).unwrap_or_default().with_timezone(&chrono::Local);
        seen.insert(t.format(if now - v.made > 60 * DAY { "%Y-%m" } else { "%Y-%m-%d" }).to_string())
    };
    let stays = |i: usize| all.get(i + 1).is_none_or(|next| !next.updated(&all[i]).is_empty());
    let newest_first = all.iter().enumerate().rev().filter(|(_, v)| v.unasked);
    newest_first.filter(|(i, v)| !first_of_its_time(v) && now - v.made > 7 * DAY && !stays(*i)).map(|(_, v)| v).collect()
}
/// Removes them. Files that other versions have as well stay there: each version has its own name for them.
pub fn thin(root: &Path, now: i64) -> io::Result<usize> {
    let going = root.join(".removing"); // so that half a version never looks like one
    remove(&going)?;
    let all = all(root)?;
    let old = surplus(&all, now);
    for v in &old {
        std::fs::rename(root.join(&v.name), &going)?;
        remove(&going)?;
    }
    Ok(old.len())
}

/// kaiHEN's diary and what it notes about its last start or game. They change all the time: with them, no two
/// backups would be the same.
const NOTES: [&str; 4] = ["/kaihen/hen-log.txt", "/kaihen/layeredfs/status.txt", "/kaihen/nro-cleanup.txt", "/kaihen/plugin-status.txt"];
pub fn is_note(path: &str) -> bool {
    NOTES.iter().any(|n| n.eq_ignore_ascii_case(path))
}
/// Installers and images of games, for this console and for emulators.
const GAMES: [&str; 13] =
    ["nsp", "nsz", "xci", "xcz", "nca", "ncz", "iso", "chd", "cso", "rvz", "wbfs", "3ds", "cia"];
/// Copies of games, which people keep among their homebrew: far too big to keep versions of, and not the setup.
pub fn left_out(path: &str, size: u64) -> bool {
    let kind = path.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    // A mod's exefs.nsp is small; a game's is not.
    size > 256 << 20 || (size > 16 << 20 && GAMES.contains(&kind.as_str()))
}

/// An entry's place on this computer.
pub fn place(item_dir: &Path, path: &str) -> PathBuf {
    if path.is_empty() {
        item_dir.to_path_buf() // join("") would add a slash
    } else {
        item_dir.join(path)
    }
}

/// `old` is still there as the record has it, as far as a look can tell.
pub fn intact(old: &Path, e: &Entry) -> bool {
    std::fs::symlink_metadata(old).is_ok_and(|m| if e.hash.is_some() { m.is_file() && m.len() == e.size } else { m.is_dir() })
}

/// The same file under a second name; a copy where the drive has no hard links.
pub fn link(old: &Path, new: &Path) -> io::Result<()> {
    if let Some(p) = new.parent() {
        std::fs::create_dir_all(p)?;
    }
    if std::fs::hard_link(old, new).is_err() {
        std::fs::copy(old, new)?;
    }
    Ok(())
}

/// Versions share files, so changing one in place would change it in all of them.
pub fn protect(file: &Path) -> io::Result<()> {
    let mut p = std::fs::metadata(file)?.permissions();
    p.set_readonly(true);
    std::fs::set_permissions(file, p)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum How {
    New,
    Changed,
    Gone,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Change {
    pub how: How,
    pub item: String,
    /// The item's id.
    pub id: String,
    /// None: the item as a whole is new or gone.
    pub path: Option<String>,
}

/// What `new` has that `old` had not, by contents: a date alone is no change.
pub fn changes(old: Option<&Version>, new: &Version) -> Vec<Change> {
    let mut out = vec![];
    let mut say = |how, i: &Item, path: Option<&str>| {
        out.push(Change { how, item: i.name.clone(), id: i.id.clone(), path: path.map(Into::into) });
    };
    for i in &new.items {
        let Some(o) = old.and_then(|v| v.item(&i.id)) else {
            say(How::New, i, None);
            continue;
        };
        let had: BTreeMap<_, _> = o.files.iter().map(|f| (&f.path, &f.hash)).collect();
        let has: BTreeMap<_, _> = i.files.iter().map(|f| (&f.path, &f.hash)).collect();
        for (p, h) in &has {
            match had.get(p) {
                None => say(How::New, i, Some(p)),
                Some(was) if was != h => say(How::Changed, i, Some(p)),
                _ => {}
            }
        }
        for p in had.keys().filter(|p| !has.contains_key(*p)) {
            say(How::Gone, i, Some(p));
        }
    }
    for o in old.iter().flat_map(|v| &v.items).filter(|o| new.item(&o.id).is_none() && !new.missing.iter().any(|m| m.id == o.id)) {
        say(How::Gone, o, None);
    }
    out
}

/// What changed, one line for each item: ("Zelda (Anna)", "2 new, 5 changed").
pub fn by_item(all: &[Change]) -> Vec<(String, String)> {
    let mut items: Vec<&Change> = vec![];
    for c in all {
        if !items.iter().any(|i| i.id == c.id) {
            items.push(c);
        }
    }
    let line = |i: &Change| match (&i.path, i.how) {
        (None, How::New) => "new".to_string(),
        (None, _) => "no longer in the backup".into(),
        _ => {
            let of = |how| all.iter().filter(|c| c.id == i.id && c.how == how).count();
            let parts = [(How::New, "new"), (How::Changed, "changed"), (How::Gone, "gone")];
            let parts: Vec<_> = parts.iter().filter(|(how, _)| of(*how) > 0).map(|(how, word)| format!("{} {word}", of(*how))).collect();
            parts.join(", ")
        }
    };
    items.iter().map(|i| (i.item.clone(), line(i))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_automatic_versions_make_room() {
        let noon = |days: i64| 1_760_000_000 / DAY * DAY + DAY / 2 - days * DAY;
        let v = |days: i64, hour: i64, unasked| {
            let mut v = Version::new("c".into(), String::new(), String::new());
            (v.made, v.unasked, v.name) = (noon(days) + hour * 3600, unasked, format!("{days} days, {hour}"));
            v
        };
        let mut all = vec![v(400, 0, true), v(30, 0, true), v(30, 1, true), v(30, 2, false), v(29, 0, true), v(3, 0, true), v(3, 1, true)];
        let gone = |all: &[Version]| surplus(all, noon(0)).iter().map(|v| v.name.clone()).collect::<Vec<_>>();
        assert_eq!(gone(&all), ["30 days, 0"]);
        // One of each month in the long run, and the newest whatever its age.
        all.splice(1..1, (100..190).rev().map(|d| v(d, 0, true)));
        assert!((85..=87).contains(&(gone(&all).len() - 1)), "{:?}", gone(&all));
        assert!(gone(&[v(400, 0, true)]).is_empty());
        // The last one before an update is the one to go back to.
        let mut updated = vec![v(30, 0, true), v(30, 1, true), v(30, 2, true), v(30, 3, true)];
        updated[..2].iter_mut().for_each(|v| v.firmware = "23.0.1".into());
        updated[2..].iter_mut().for_each(|v| v.firmware = "23.1.0".into());
        assert_eq!(gone(&updated), ["30 days, 2", "30 days, 0"]);

        let root = std::env::temp_dir().join(format!("ns2-thin-{}", std::process::id()));
        for v in [&all[0], &v(30, 0, true), &v(30, 1, true)] {
            std::fs::create_dir_all(root.join(&v.name).join("setup")).unwrap();
            v.save(&root.join(&v.name)).unwrap();
        }
        let file = |n: &str| root.join(n).join("setup/a");
        std::fs::write(file("30 days, 0"), "shared").unwrap();
        protect(&file("30 days, 0")).unwrap();
        link(&file("30 days, 0"), &file("30 days, 1")).unwrap();
        assert_eq!(thin(&root, noon(0)).unwrap(), 1);
        assert_eq!(super::all(&root).unwrap().len(), 2);
        assert!(!root.join("30 days, 0").exists() && std::fs::read(file("30 days, 1")).unwrap() == b"shared");
        std::fs::remove_dir_all(root).unwrap();
    }
}
