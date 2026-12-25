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
