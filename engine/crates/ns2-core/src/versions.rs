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
    /// Its folder's name; not in the record, because people may rename it.
    #[serde(skip)]
    pub name: String,
}

impl Version {
    pub fn new(console: String, console_name: String, firmware: String) -> Self {
        Self { format: FORMAT, console, console_name, firmware, made: 0, items: vec![], without: vec![], name: String::new() }
    }
    pub fn item(&self, id: &str) -> Option<&Item> {
        self.items.iter().find(|i| i.id == id)
    }
    pub fn load(dir: &Path) -> io::Result<Option<Self>> {
        let text = match std::fs::read(dir.join(RECORD)) {
            Err(e) if matches!(e.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => return Ok(None),
            r => r?,
        };
        let bad = |e: String| io::Error::other(format!("{}: {e}", dir.join(RECORD).display()));
        let mut v: Self = serde_json::from_slice(&text).map_err(|e| bad(e.to_string()))?;
        if v.format != FORMAT {
            return Err(bad("made by a newer NS2Upload".into()));
        }
        v.name = dir.file_name().unwrap_or_default().to_string_lossy().into_owned();
        Ok(Some(v))
    }
    /// Whole or not at all.
    pub fn save(&self, dir: &Path) -> io::Result<()> {
        let tmp = dir.join(format!("{RECORD}.new"));
        std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        std::fs::File::open(&tmp)?.sync_all()?;
        std::fs::rename(&tmp, dir.join(RECORD))
    }
}

/// Every finished version in `root`, oldest first.
pub fn all(root: &Path) -> io::Result<Vec<Version>> {
    let mut found = vec![];
    for e in std::fs::read_dir(root)? {
        let e = e?;
        if e.file_type()?.is_dir() && e.file_name() != UNFINISHED {
            found.extend(Version::load(&e.path())?);
        }
    }
    found.sort_by(|a, b| (a.made, &a.name).cmp(&(b.made, &b.name)));
    Ok(found)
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
    for o in old.iter().flat_map(|v| &v.items).filter(|o| new.item(&o.id).is_none()) {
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
        (None, _) => "no longer on the console".into(),
        _ => {
            let of = |how| all.iter().filter(|c| c.id == i.id && c.how == how).count();
            let parts = [(How::New, "new"), (How::Changed, "changed"), (How::Gone, "gone")];
            let parts: Vec<_> = parts.iter().filter(|(how, _)| of(*how) > 0).map(|(how, word)| format!("{} {word}", of(*how))).collect();
            parts.join(", ")
        }
    };
    items.iter().map(|i| (i.item.clone(), line(i))).collect()
}
