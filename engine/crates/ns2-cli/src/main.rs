//! `ns2`: talks to NS2Upload's helper on a Switch 2.
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ns2_core::client::{mode, Client, Mode, Pairing, Say};
use ns2_core::versions::{by_item, changes, How, Version};
use ns2_core::{backup, find, restore, transfer, Res};

const USAGE: &str = "usage: ns2 [--state <folder>] <console address> <command>

  info                    what answers there (pairs first when the console does not know this computer)
  send <file|folder> <folder on the SD card>
                          copies it there; run it again to go on with an upload that stopped
  get <path on the SD card> <folder>
                          copies a file or folder from the console; run it again to go on with one that stopped
  list <folder on the SD card>
                          every file in it, with its size
  backup <folder> [--without <name>]...
                          copies all saves and the SD card's homebrew into the folder, as a new version;
                          older versions stay, and only what changed is sent and takes space.
                          Copies of games are left out, and so is each <name> at the top of the card
                          (remembered for the next time; --without \"\" forgets them)

  restore <folder>/<version>/<what>
                          puts that part of a backup back: setup/switch/app, a save's folder, or setup for
                          all of it. Backs up first, and asks on the console before it changes anything

ns2 find                  looks for consoles with NS2Upload open in your home network
ns2 history <folder> [<version>]
                          the versions in a backup folder, or everything that changed in one

Paths on the SD card start with /, like /switch.";

fn mib(b: u64) -> f64 {
    b as f64 / 1048576.0
}

fn tell(s: Say) {
    match s {
        Say::Line(l) => eprintln!("{l}..."),
        Say::Moved(m) => eprintln!(
            "  {:.0} of {:.0} MiB, {} of {} files, {:.1} MiB/s",
            mib(m.bytes),
            mib(m.total),
            m.files,
            m.files_total,
            m.per_second / 1048576.0
        ),
        Say::Button { written, deleted, .. } => {
            eprintln!("Now look at the console: X puts it back, B does not. ({written} files to write, {deleted} to delete)")
        }
    }
}

/// The console, after asking for the code on the TV when it does not know this computer.
async fn open(console: &str, state: PathBuf) -> Res<Client> {
    let c = Client::new(console, state, Arc::new(tell))?;
    let _console = c.hold().await?;
    match c.pair().await? {
        Pairing::Known(s) => s.close().await,
        Pairing::Code(wanted) => {
            eprint!("The Switch 2 shows a code. Type it here: ");
            std::io::stderr().flush()?;
            let line = tokio::task::spawn_blocking(|| {
                let mut l = String::new();
                std::io::stdin().read_line(&mut l).map(|_| l)
            });
            wanted.enter(&line.await??).await?;
            eprintln!("Paired.");
        }
    }
    Ok(c)
}

fn print_changes(all: &[ns2_core::versions::Change]) {
    for (item, what) in by_item(all) {
        println!("  {item}: {what}");
    }
}

async fn put_back(c: &Client, path: &str) -> Res<()> {
    let r = restore::restore(c, Path::new(path)).await?;
    if r.written + r.deleted == 0 {
        println!("{} is already as it was in that version", r.what);
    } else {
        println!("{} is back as it was: {} files written, {} deleted, all of it checked", r.what, r.written, r.deleted);
        println!("What was there before is in the backup {}", r.before);
    }
    Ok(())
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
        for (what, from, to) in old.iter().flat_map(|o| new.updated(o)) {
            println!("  The first one after an update: {what} {from} -> {to}");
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
        std::env::home_dir().ok_or("there is no home folder: use --state")?.join(".ns2upload")
    };
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args[..] {
        ["find"] => {
            let found = find::look(find::places(None)).await?;
            found.iter().for_each(|f| println!("{}", f.address()));
            if found.is_empty() {
                return Err("No console answers. Open NS2Upload on it, in the same network as this computer".into());
            }
            Ok(())
        }
        ["history", folder] => history(folder, None),
        ["history", folder, version] => history(folder, Some(version)),
        [console, "info"] => {
            let c = open(console, state).await?;
            let _console = c.hold().await?;
            let s = c.paired().await?;
            let (i, m) = (c.info(&s).await?, mode(&s).await?);
            let how = match m {
                Mode { background: false, .. } => String::new(),
                Mode { game: 0, .. } => " in the background".into(),
                Mode { game, .. } => format!(" in the background, while {game:016X} is open"),
            };
            println!("{} ({}), system {}, helper {}{how}", i.name, i.platform, i.firmware, i.helper);
            Ok(())
        }
        [console, "list", path] => {
            let files = transfer::list(&open(console, state).await?, path).await?;
            for (path, size) in &files {
                println!("{size:>12}  {path}");
            }
            println!("{} files, {:.1} MiB", files.len(), mib(files.iter().map(|f| f.1).sum()));
            Ok(())
        }
        [console, "send", src, folder] => {
            let r = transfer::send(&open(console, state).await?, Path::new(src), folder).await?;
            println!(
                "{}: {} files, {:.1} MiB in all. This run sent {:.1} MiB in {:.1} s ({:.1} MiB/s), {:.1} MiB of it twice",
                r.dest,
                r.files,
                mib(r.bytes),
                mib(r.sent),
                r.seconds,
                mib(r.sent) / r.seconds,
                mib(r.twice)
            );
            if let Some(w) = r.warning() {
                println!("{w}");
            }
            Ok(())
        }
        [console, "get", path, folder] => {
            let r = transfer::get(&open(console, state).await?, path, Path::new(folder)).await?;
            let had = if r.sent < r.bytes { format!(" in all. This run got {:.1} MiB", mib(r.sent)) } else { String::new() };
            println!("{}: {} files, {:.1} MiB{had} in {:.1} s ({:.1} MiB/s)", r.dest, r.files, mib(r.bytes), r.seconds, mib(r.sent) / r.seconds);
            if let Some(w) = r.warning() {
                println!("{w}");
            }
            Ok(())
        }
        [console, "restore", path] => put_back(&open(console, state).await?, path).await,
        [console, "backup", folder, ref without @ ..] => make_backup(&open(console, state).await?, folder, without).await,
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
