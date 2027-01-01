//! `backup` against the stand-in console.
use std::collections::BTreeMap;
use std::sync::atomic::Ordering::SeqCst;

use super::*;
use crate::stand_in::{Bench, Restless};
use crate::versions::How;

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
    b.put("kaihen/hen-log.txt", b"started");
    b.put("kaihen/x.ini", b"y");
    b.put("kaihen/layeredfs/status.txt", b"game 1");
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

    assert!(b.at(&one.made, "setup/kaihen/x.ini").exists() && !b.at(&one.made, "setup/kaihen/hen-log.txt").exists());
    b.put("kaihen/hen-log.txt", b"started, and more"); // no reason for a version
    b.put("kaihen/layeredfs/status.txt", b"game 2");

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

/// The console hears which state of each save is in the backup, and never one that is not; the games' pictures come along.
#[tokio::test(flavor = "multi_thread")]
async fn the_console_hears_what_is_in_it() {
    let b = Bench::new("told").await;
    b.save(7, "Anna", 1, b"level 1");
    b.save(8, "Ben", 5, b"level 5");
    b.console.old.store(true, SeqCst);
    assert!(b.run().await.made.is_some());
    let cover = crate::told::cover(&b.root(), KART).unwrap();
    assert!(b.console.told.lock().unwrap().is_empty() && !cover.exists());

    b.console.old.store(false, SeqCst);
    assert!(b.run().await.made.is_none()); // also when there was nothing to copy
    let told = || b.console.told.lock().unwrap().iter().copied().collect::<std::collections::BTreeMap<_, _>>();
    assert_eq!(told(), [(7, 1), (8, 5)].into());
    assert_eq!(std::fs::read(&cover).unwrap(), crate::stand_in::COVER.repeat(20));

    b.save(7, "Anna", 2, b"level 2");
    b.save(8, "Ben", 6, b"level 6");
    b.console.in_use().insert(8); // the game runs: its save in the backup stays the older one
    std::thread::sleep(Duration::from_secs(1));
    assert!(b.run().await.made.is_some());
    assert_eq!(told(), [(7, 2)].into());
    assert_eq!(history(&b.root()).unwrap().len(), 2); // the pictures' folder is no version
    assert!(crate::told::cover(&b.root(), "../../../../etc/x").is_none() && crate::told::cover(&b.root(), "0100").is_none());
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
    b.console.speed.store(60 << 20, SeqCst);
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

#[tokio::test(flavor = "multi_thread")]
async fn a_console_still_ending_the_last_run_is_waited_for() {
    let b = Bench::new("busy").await;
    b.save(7, "Anna", 1, b"level 1");
    b.put("config/x/y", b"z");
    b.console.busy.store(3, SeqCst);
    let one = b.run().await;
    assert!(one.problems.is_empty(), "{:?}", one.problems);
    assert_eq!(std::fs::read(b.at(&one.made, &format!("saves/Anna/{KART}/slot/a"))).unwrap(), b"level 1");

    // One that stays busy is not waited for without end, and there is always a reason.
    b.save(7, "Anna", 2, b"level 2");
    std::fs::remove_dir_all(b.dir.join("sd/config")).unwrap();
    b.console.busy.store(u64::MAX, SeqCst);
    let two = b.run().await;
    assert_eq!(two.problems, ["Kart (Anna) is the copy from before: the console is busy"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_that_changes_while_it_is_copied_is_named_and_copied_again() {
    let b = Bench::new("restless").await;
    b.put("switch/big", &noise(8 << 20, 1));
    b.put("switch/other", b"holds still");
    let writer = Restless::new(b.dir.join("sd/switch/big"));
    let one = b.run().await;
    drop(writer);
    assert!(one.made.is_some());
    let why = "/switch is copied, but these files changed meanwhile and may be part old, part new: big";
    assert_eq!(one.problems, [why]);

    // Size and date are those the first copy was made with, which must not pass for the same file.
    std::thread::sleep(Duration::from_secs(1));
    let two = b.run().await;
    assert!(two.problems.is_empty(), "{:?}", two.problems);
    let now = two.made.or(two.last);
    assert!(tree(&b.at(&now, "setup/switch")) == tree(&b.dir.join("sd/switch")));
    b.sent();
    assert!(b.run().await.made.is_none());
    assert!(b.sent() < 100_000, "a good copy is not made again");
}

const SECOND: Duration = Duration::from_millis(1100); // versions are named in seconds
/// A backup whose program is closed after the console has sent so much.
async fn close_after(b: &Bench, bytes: u64) {
    b.sent();
    let enough = async {
        while b.console.sent.load(SeqCst) < bytes {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    };
    let root = b.root();
    tokio::select! {
        r = backup(&b.client, &root, None) => panic!("it ended too soon: {:?}", r.map(|o| o.made)),
        () = enough => {}
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_save_that_was_cut_off_is_read_anew() {
    let b = Bench::new("cut-save").await;
    let save = |level: u8| {
        b.save(7, "Anna", level.into(), &[level]);
        for i in 0..60 {
            b.put(&format!(".ns2-saves/0000000000000007/slot/f{i}"), &noise(2 << 20, i ^ level));
        }
        // The console gives no dates for what is in a save.
        for f in std::fs::read_dir(b.dir.join("sd/.ns2-saves/0000000000000007/slot")).unwrap() {
            let f = std::fs::File::options().write(true).open(f.unwrap().path()).unwrap();
            f.set_modified(std::time::UNIX_EPOCH + Duration::from_secs(1_700_000_000)).unwrap();
        }
    };
    save(1);
    close_after(&b, 60 << 20).await;
    // The game saves again: the same names and sizes, and a save has no dates.
    save(100);
    let one = b.run().await;
    let here = tree(&b.at(&one.made, &format!("saves/Anna/{KART}")));
    let there = tree(&b.dir.join("sd/.ns2-saves/0000000000000007"));
    let old = here.iter().filter(|(p, data)| there[*p] != **data).count();
    assert_eq!((here.len(), old), (61, 0), "files from before the game saved");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_save_that_stayed_the_same_goes_on() {
    let b = Bench::new("same-save").await;
    b.save(7, "Anna", 1, b"level 1");
    b.put(".ns2-saves/0000000000000007/big", &noise(40 << 20, 3));
    b.console.speed.store(40 << 20, SeqCst);
    // Longer than any of these connections lasts.
    b.console.cut_again.store(16 << 20, SeqCst);
    b.console.cut_after.store(16 << 20, SeqCst);
    let one = b.run().await;
    let (cuts, sent) = (b.console.cuts.load(SeqCst), b.sent() >> 20);
    assert!((2..=9).contains(&cuts) && sent < 40 + cuts * 14, "{sent} MiB for 40 over {cuts} breaks");
    assert!(one.problems.is_empty(), "{:?}", one.problems);
    let here = tree(&b.at(&one.made, &format!("saves/Anna/{KART}")));
    assert!(here == tree(&b.dir.join("sd/.ns2-saves/0000000000000007")));
}

/// With a number in it: after so many downloads, one that ended well looks as if the connection broke at its very end.
pub(crate) const LOSE_THE_END: &str = "lose-the-end";
/// The same for the call that closes a save after it was copied.
const LOSE_THE_CLOSE: &str = "lose-the-close";
pub(crate) fn the_end_gets_lost(state: &Path) -> bool {
    is_lost(&state.join(LOSE_THE_END))
}
pub(super) fn the_close_gets_lost(state: &Path) -> bool {
    is_lost(&state.join(LOSE_THE_CLOSE))
}
fn is_lost(file: &Path) -> bool {
    let Some(n) = std::fs::read_to_string(file).ok().and_then(|n| n.parse::<u32>().ok()) else { return false };
    if n > 0 {
        std::fs::write(file, (n - 1).to_string()).unwrap();
        return false;
    }
    std::fs::remove_file(file).unwrap();
    true
}

/// The connection breaks when everything has arrived and is in its place, and only the last word is missing.
#[tokio::test(flavor = "multi_thread")]
async fn a_copy_that_is_complete_is_not_made_again() {
    const BIG: usize = 12 << 20;
    // The save comes first, then the file, then the folder.
    for (which, breaks_later) in [(0, false), (1, false), (2, false), (0, true), (1, true), (2, true)] {
        let b = Bench::new(&format!("very-end-{which}-{breaks_later}")).await;
        b.save(7, "Anna", 1, b"level 1");
        b.put(".ns2-saves/0000000000000007/big", &noise(BIG, 3));
        b.put("lone.bin", &noise(BIG, 4));
        b.put("switch/app/a.bin", &noise(BIG, 5));
        let lost = b.client.state.join(LOSE_THE_END);
        std::fs::write(&lost, which.to_string()).unwrap();
        if breaks_later {
            // It has to get on also when the connection goes on breaking.
            b.console.speed.store(40 << 20, SeqCst);
            b.console.cut_after.store(16 << 20, SeqCst);
            b.console.cut_again.store(16 << 20, SeqCst);
        }
        let one = b.run().await;
        let (sent, cuts) = (b.sent() >> 20, b.console.cuts.load(SeqCst));
        assert!(!lost.exists(), "it was not lost");
        assert!(one.problems.is_empty(), "{:?}", one.problems);
        assert!(tree(&b.at(&one.made, "setup/switch")) == tree(&b.dir.join("sd/switch")), "{which}");
        assert!(std::fs::read(b.at(&one.made, "setup/lone.bin")).unwrap() == noise(BIG, 4), "{which}");
        assert!(tree(&b.at(&one.made, &format!("saves/Anna/{KART}"))) == tree(&b.dir.join("sd/.ns2-saves/0000000000000007")), "{which}");
        assert!(sent < 40 + cuts * 14, "{which}: {sent} MiB for 36 over {cuts} breaks: it was sent again although it was there");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_save_that_was_copied_is_not_read_again_to_close_it() {
    let b = Bench::new("close").await;
    b.save(7, "Anna", 1, b"level 1");
    b.put(".ns2-saves/0000000000000007/big", &noise(12 << 20, 3));
    let first = b.run().await;
    // Also when some of its files are those of the last version already.
    b.save(7, "Anna", 2, b"level 2");
    b.put(".ns2-saves/0000000000000007/new", &noise(12 << 20, 4));
    let lost = b.client.state.join(LOSE_THE_CLOSE);
    std::fs::write(&lost, "0").unwrap();
    b.sent();
    let one = b.run().await;
    let sent = b.sent() >> 20;
    assert!(!lost.exists() && sent < 28, "{sent} MiB for 24: it was read again");
    assert!(one.problems.is_empty() && one.made != first.made, "{:?}", one.problems);
    assert!(tree(&b.at(&one.made, &format!("saves/Anna/{KART}"))) == tree(&b.dir.join("sd/.ns2-saves/0000000000000007")));
    assert!(b.run().await.made.is_none(), "nothing changed since");
    assert!(b.console.in_use.lock().unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn waits_until_a_stopped_one_has_written_its_last_file() {
    let b = Bench::new("still-writing").await;
    b.save(7, "Anna", 1, b"level 1");
    for i in 0..60 {
        b.put(&format!(".ns2-saves/0000000000000007/slot/f{i}"), &noise(2 << 20, i));
    }
    close_after(&b, 60 << 20).await;
    let work = b.root().join(UNFINISHED);
    let job = std::fs::read_dir(work.join(".jobs")).unwrap().map(|e| e.unwrap().path()).find(|p| p.is_dir()).unwrap(); // beside the note `begin` makes
    let lock = std::fs::File::options().write(true).open(job.join("run.lock")).unwrap();
    lock.lock().unwrap(); // as AVA1 has it while something still writes
    let slot = part(&work.join(format!("saves/Anna/{KART}"))).join("slot");
    let late = std::thread::spawn(move || {
        for i in 0..500 {
            let _ = std::fs::create_dir_all(&slot).and_then(|()| std::fs::write(slot.join(format!("late{i}")), b"late"));
            std::thread::sleep(Duration::from_millis(2));
        }
        drop(lock);
    });
    b.save(7, "Anna", 2, b"level 2"); // so what the first one left is of no use
    let one = b.run().await;
    late.join().unwrap();
    assert!(one.problems.is_empty(), "{:?}", one.problems);
    let here = tree(&b.at(&one.made, &format!("saves/Anna/{KART}")));
    assert!(here == tree(&b.dir.join("sd/.ns2-saves/0000000000000007")), "{:?}", here.keys());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_big_file_in_a_save_is_part_of_it() {
    let b = Bench::new("big-save").await;
    b.save(7, "Anna", 1, b"level 1");
    std::fs::File::create(b.dir.join("sd/.ns2-saves/0000000000000007/world.iso")).unwrap().set_len(20 << 20).unwrap();
    let one = b.run().await;
    assert_eq!(std::fs::metadata(b.at(&one.made, &format!("saves/Anna/{KART}/world.iso"))).unwrap().len(), 20 << 20);
    assert_eq!(one.left_out, (0, 0));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_backup_that_was_asked_for_stays() {
    let b = Bench::new("asked").await;
    b.save(7, "Anna", 1, b"level 1");
    let unasked = |v: usize| history(&b.root()).unwrap()[v].unasked;
    backup_unasked(&b.client, &b.root(), None).await.unwrap();
    assert!(unasked(0));
    // Nothing changed: the backup that was asked for is the one there is.
    assert!(b.run().await.made.is_none() && !unasked(0));
    backup_unasked(&b.client, &b.root(), None).await.unwrap();
    assert!(!unasked(0));
}

#[tokio::test(flavor = "multi_thread")]
async fn one_bad_name_costs_only_what_it_belongs_to() {
    let b = Bench::new("names").await;
    b.save(7, "Anna", 1, b"level 1");
    b.put("switch/app.nro", b"works");
    // 249 bytes, and 9 more while it arrives: too long, but not for Windows, which counts characters.
    let long = "あ".repeat(83);
    b.put(&long, b"a long name");
    b.console.also.lock().unwrap().push("../../victim".into());
    b.put("../victim", b"x");
    let one = b.run().await;
    let fits = cfg!(windows);
    assert_eq!(one.problems.len(), if fits { 1 } else { 2 }, "{:?}", one.problems);
    assert!(one.problems.iter().any(|p| p.contains("no name for a file")));
    assert_eq!(one.problems.iter().any(|p| p.contains("cannot store")), !fits);
    assert_eq!(b.at(&one.made, "setup").join(&long).exists(), fits);
    assert_eq!(std::fs::read(b.at(&one.made, &format!("saves/Anna/{KART}/slot/a"))).unwrap(), b"level 1");
    assert!(b.at(&one.made, "setup/switch/app.nro").exists());
    assert!(!b.root().join("victim").exists() && !b.root().join("../victim.ava-part").exists());
}

/// The helper lists a file that a program has open without any permission (`in_use`); here it has none.
#[cfg(unix)]
#[tokio::test(flavor = "multi_thread")]
async fn a_file_that_is_open_costs_only_itself() {
    use crate::{restore::restore, transfer::get};
    let b = Bench::new("open").await;
    let open = |yes: bool| {
        let mode = std::os::unix::fs::PermissionsExt::from_mode(if yes { 0 } else { 0o644 });
        std::fs::set_permissions(b.dir.join("sd/config/menu/set.cfg"), mode).unwrap();
    };
    b.put("config/menu/set.cfg", b"first");
    b.put("config/tool/a.ini", b"a");
    open(true);
    let one = b.run().await;
    assert_eq!(one.problems, ["/config/menu/set.cfg is not in this backup: a program on the console has it open"]);
    assert_eq!(tree(&b.at(&one.made, "setup/config")), BTreeMap::from([("tool/a.ini".into(), b"a".to_vec())]));
    // Not known is not the same as not there: putting that folder back would delete the file.
    let why = restore(&b.client, &b.at(&one.made, "setup/config")).await.err().unwrap().to_string();
    assert!(why.contains("/config/menu/set.cfg could not be read"), "{why}");
    let why = get(&b.client, "/config", &b.dir.join("got")).await.err().unwrap().to_string();
    assert!(why.contains("close it first: menu/set.cfg") && !b.dir.join("got/config").exists(), "{why}");

    open(false);
    let two = b.run().await;
    assert!(two.problems.is_empty() && std::fs::read(b.at(&two.made, "setup/config/menu/set.cfg")).unwrap() == b"first");

    b.put("config/menu/set.cfg", b"second");
    b.put("config/tool/a.ini", b"changed");
    open(true);
    let three = b.run().await;
    assert_eq!(three.problems, ["/config/menu/set.cfg is the copy from before: a program on the console has it open"]);
    let has = tree(&b.at(&three.made, "setup/config"));
    assert_eq!(has, BTreeMap::from([("menu/set.cfg".into(), b"first".to_vec()), ("tool/a.ini".into(), b"changed".to_vec())]));
    let v = Version::load(&b.at(&three.made, "")).unwrap().unwrap();
    assert!(v.item("setup:/config").unwrap().old_because.as_ref().unwrap().contains("only menu/set.cfg"));
    // What the last backup does not have as it is now is not replaced; what is beside it is.
    let why = restore(&b.client, &b.at(&two.made, "setup/config")).await.err().unwrap().to_string();
    assert!(why.contains("nothing is replaced: /config/menu/set.cfg"), "{why}");
    assert_eq!(restore(&b.client, &b.at(&two.made, "setup/config/tool")).await.unwrap().written, 1);
    assert_eq!(std::fs::read(b.dir.join("sd/config/tool/a.ini")).unwrap(), b"a");

    open(false);
    let four = b.run().await;
    assert!(four.problems.is_empty() && std::fs::read(b.at(&four.made, "setup/config/menu/set.cfg")).unwrap() == b"second");
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_stays_of_what_is_left_out_after_all() {
    let b = Bench::new("leftovers").await;
    b.put("config/x", b"y");
    for i in 0..60 {
        b.put(&format!("roms/{i}"), &noise(1 << 20, i));
    }
    close_after(&b, 40 << 20).await;
    assert!(b.root().join(UNFINISHED).join("setup/roms.ava-part").exists(), "it stopped in the middle of it");
    let one = b.without(Some(vec!["roms".into()])).await;
    let names: Vec<_> = std::fs::read_dir(b.at(&one.made, "setup")).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(names, ["config"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_damaged_record_does_not_cost_the_other_versions() {
    let b = Bench::new("damaged").await;
    b.put("switch/app", b"one");
    let one = b.run().await;
    std::thread::sleep(SECOND);
    b.put("switch/app", b"two");
    let two = b.run().await;
    std::fs::write(b.at(&two.made, RECORD), b"{ \"format\": 1,").unwrap();
    assert_eq!(history(&b.root()).unwrap().iter().map(|v| v.name.clone()).collect::<Vec<_>>(), [one.made.unwrap()]);
    std::thread::sleep(SECOND);
    let three = b.run().await;
    assert!(three.made.is_some() && three.problems[0].contains(two.made.as_ref().unwrap()), "{:?}", three.problems);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_update_is_a_version_of_its_own() {
    let b = Bench::new("updated").await;
    let system = |v: &str| *b.console.firmware.lock().unwrap() = Some(v.into());
    system("23.0.1");
    b.put("kaihen/system.json", br#"{"version":"20261208.1","components":[]}"#);
    let one = b.run().await;
    assert!(b.run().await.made.is_none());
    system("23.1.0");
    std::thread::sleep(SECOND);
    let two = b.run().await;
    assert!(two.made.is_some() && two.changes.is_empty(), "no file changed, but the system did");
    b.put("kaihen/system.json", br#"{"version":"20261219.1","components":[]}"#);
    std::thread::sleep(SECOND);
    b.run().await;
    let all = history(&b.root()).unwrap();
    assert_eq!(all[0].name, one.made.unwrap());
    assert_eq!(all[1].updated(&all[0]), [("System", "23.0.1".into(), "23.1.0".into())]);
    assert_eq!(all[2].updated(&all[1]), [("kaiHEN", "20261208.1".into(), "20261219.1".into())]);
}

/// Without it a large file (from 8 MiB) is checked again in full at each new connection (AVA1 1.0.34).
#[test]
fn a_large_file_it_wrote_itself_counts_as_checked() {
    let dir = std::env::temp_dir().join(format!("ns2-untouched-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let data = noise(8 << 20, 1);
    std::fs::write(dir.join("a.bin"), &data).unwrap();
    let m = ava1::manifest::single(&ava1::source::LocalSource::new(dir.clone()), "a.bin").unwrap();
    let to = dir.join("copy.bin");
    let sink = Skipping(LocalSink::new(to.clone(), true).with_log(false, PackOpts::default()));
    sink.prepare(&m).unwrap();
    sink.write_at(0, 0, &data).unwrap();
    assert!(sink.untouched(0));
    std::fs::write(part(&to), b"somebody else").unwrap();
    assert!(!sink.untouched(0));
    drop(sink);
    std::fs::remove_dir_all(dir).unwrap();
}
