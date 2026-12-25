//! `restore` against the stand-in console of backup_tests.rs.
use std::sync::atomic::Ordering::SeqCst;

use super::*;
use crate::backup::tests::{tree, KART};
use crate::stand_in::Bench;

const SECOND: Duration = Duration::from_millis(1100); // versions are named, and files dated, in seconds

async fn put_back(b: &Bench, version: &str, what: &str) -> Res<Restored> {
    restore(&b.client, &b.root().join(version).join(what)).await
}
fn error<T>(r: Res<T>) -> String {
    r.err().expect("it should have been refused").to_string()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_folder_is_as_it_was_and_the_rest_is_left_alone() {
    let b = Bench::new("restore").await;
    let sd = b.dir.join("sd");
    b.put("switch/app/app.nro", b"works");
    b.put("switch/app/data/a", b"a");
    b.put("switch/ns2upload.nro", b"helper 1");
    b.put("switch/other.nro", b"other 1");
    b.put("kaihen/hen-log.txt", b"started");
    let one = b.run().await.made.unwrap();
    let was = tree(&sd.join("switch/app"));

    std::thread::sleep(SECOND);
    b.put("switch/app/app.nro", b"BROKEN");
    std::fs::remove_dir_all(sd.join("switch/app/data")).unwrap();
    b.put("switch/app/new/plugin", b"bad");
    b.put("switch/other.nro", b"other 2");
    b.put("switch/ns2upload.nro", b"helper 2");
    b.put("kaihen/hen-log.txt", b"started twice");
    // Refused on the console: nothing happens, but the backup of now was made.
    let broken = tree(&sd.join("switch/app"));
    b.console.refuse.store(true, SeqCst);
    assert!(error(put_back(&b, &one, "setup/switch/app").await).contains("refused on the console"));
    assert_eq!(tree(&sd.join("switch/app")), broken);
    b.console.refuse.store(false, SeqCst);

    let r = put_back(&b, &one, "setup/switch/app").await.unwrap();
    assert_eq!((r.what.as_str(), r.written, r.deleted), ("/switch/app", 2, 1));
    assert_eq!(tree(&sd.join("switch/app")), was);
    assert!(!sd.join("switch/app/new").exists());
    assert_eq!(std::fs::read(sd.join("switch/other.nro")).unwrap(), b"other 2");
    let kept = b.root().join(&r.before).join("setup/switch/app/new/plugin");
    assert_eq!(std::fs::read(kept).unwrap(), b"bad", "what was replaced can be had back");
    assert!(!b.root().join(".restoring").exists());

    // Again: nothing to do, and nobody is asked.
    let asked = b.console.plans.lock().unwrap().len();
    let r = put_back(&b, &one, "setup/switch/app").await.unwrap();
    assert_eq!((r.written, r.deleted, b.console.plans.lock().unwrap().len()), (0, 0, asked));

    // The whole setup: the helper itself stays the current one, unless it is asked for.
    let r = put_back(&b, &one, "setup").await.unwrap();
    assert_eq!((r.written, r.deleted), (1, 0));
    assert_eq!(std::fs::read(sd.join("switch/other.nro")).unwrap(), b"other 1");
    assert_eq!(std::fs::read(sd.join("switch/ns2upload.nro")).unwrap(), b"helper 2");
    assert_eq!(put_back(&b, &one, "setup/switch/ns2upload.nro").await.unwrap().written, 1);

    // A whole folder at the top of the card that is gone.
    std::fs::remove_dir_all(sd.join("switch")).unwrap();
    assert_eq!(put_back(&b, &one, "setup/switch/app/data").await.unwrap().written, 1);
    assert_eq!(tree(&sd.join("switch")).len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_save_is_put_back_as_a_whole() {
    let b = Bench::new("restore-save").await;
    b.save(7, "Anna", 1, b"level 9");
    b.save(8, "Ben", 1, b"ben");
    let one = b.run().await.made.unwrap();
    std::thread::sleep(SECOND);
    b.save(7, "Anna", 2, b"level 1, by mistake");
    b.put(".ns2-saves/0000000000000007/extra", b"x");
    let save = format!("saves/Anna/{KART}");
    let r = put_back(&b, &one, &save).await.unwrap();
    assert_eq!((r.what.as_str(), r.written, r.deleted), ("Kart (Anna)", 1, 1));
    let there = tree(&b.dir.join("sd/.ns2-saves/0000000000000007"));
    assert_eq!(there, tree(&b.root().join(&one).join(&save)));
    assert!(b.console.plans.lock().unwrap()[0].starts_with("ns2-restore 1\nsave 0000000000000007\n"));
    assert_eq!(std::fs::read(b.root().join(&r.before).join(&save).join("slot/a")).unwrap(), b"level 1, by mistake");

    // Not while its game has it open, not half a save, and not into a save that is gone.
    std::thread::sleep(SECOND);
    b.save(7, "Anna", 3, b"level 2");
    b.console.in_use().insert(7);
    assert!(error(put_back(&b, &one, &save).await).contains("close the game first"));
    b.console.in_use().clear();
    assert!(error(put_back(&b, &one, &format!("{save}/slot")).await).contains("as a whole"));
    b.console.forget(7);
    assert!(error(put_back(&b, &one, &save).await).contains("start the game once"));
    assert_eq!(b.console.plans.lock().unwrap().len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn what_would_lose_something_is_refused() {
    let b = Bench::new("restore-refused").await;
    b.put("switch/a", b"file");
    b.put("switch/big", b"small once");
    b.put("roms/x", b"rom");
    let one = b.run().await.made.unwrap();
    std::thread::sleep(SECOND);
    let sd = b.dir.join("sd");
    std::fs::remove_file(sd.join("switch/a")).unwrap();
    b.put("switch/a/now-a-folder", b"x");
    assert!(error(put_back(&b, &one, "setup/switch/a").await).contains("is a folder now"));
    std::fs::File::options().write(true).open(sd.join("switch/big")).unwrap().set_len(300 << 20).unwrap();
    assert!(error(put_back(&b, &one, "setup/switch/big").await).contains("backups leave out"));
    b.without(Some(vec!["roms".into()])).await;
    assert!(error(put_back(&b, &one, "setup/roms").await).contains("--without"));
    assert!(error(put_back(&b, &one, "setup").await).contains("--without"));
    // A file that changed here since it was backed up is not what was there.
    b.put("config/c", b"right");
    let two = b.run().await.made.unwrap();
    let here = b.root().join(&two).join("setup/config/c");
    std::fs::remove_file(&here).unwrap();
    std::fs::write(&here, b"wrong").unwrap();
    std::thread::sleep(SECOND);
    b.put("config/c", b"other");
    assert!(error(put_back(&b, &two, "setup/config").await).contains("changed or damaged"));
    assert!(error(put_back(&b, &two, "").await).contains("name what to put back"));
    assert!(error(restore(&b.client, &b.dir).await).contains("not in a backup"));
    assert!(b.console.plans.lock().unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn needs_the_program_with_its_button() {
    let b = Bench::new("restore-background").await;
    b.put("switch/app", b"one");
    let one = b.run().await.made.unwrap();
    b.put("switch/app", b"two");
    *b.console.background.lock().unwrap() = Some(0);
    let why = error(put_back(&b, &one, "setup/switch").await);
    assert!(why.contains("open NS2Upload on the console"), "{why}");
    assert_eq!(crate::backup::history(&b.root()).unwrap().len(), 1, "refused before it did anything");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_good_save_can_be_had_back_after_a_backup_in_the_middle_of_a_game() {
    let b = Bench::new("restore-after-game").await;
    b.save(7, "Anna", 1, b"good");
    let one = b.run().await.made.unwrap();
    b.console.in_use().insert(7);
    b.save(7, "Anna", 2, b"good");
    let during = b.run().await;
    assert!(during.made.is_none() && during.unread.len() == 1);
    b.console.in_use().clear();
    std::thread::sleep(SECOND);
    b.save(7, "Anna", 3, b"bad");
    let r = put_back(&b, &one, &format!("saves/Anna/{KART}")).await.unwrap();
    assert_eq!((r.written, r.deleted), (1, 0));
    assert_eq!(std::fs::read(b.dir.join("sd/.ns2-saves/0000000000000007/slot/a")).unwrap(), b"good");
}

#[tokio::test(flavor = "multi_thread")]
async fn what_a_version_could_not_read_is_not_deleted() {
    let b = Bench::new("restore-unread").await;
    b.put("config/app.ini", b"mine");
    b.put("switch/app", b"one");
    b.console.unreadable.lock().unwrap().insert("config".into());
    let first = b.run().await;
    let one = first.made.unwrap();
    b.console.unreadable.lock().unwrap().clear();
    assert!(first.problems[0].contains("/config is not in this backup"), "{:?}", first.problems);
    std::thread::sleep(SECOND);
    b.put("switch/app", b"number two");
    assert!(error(put_back(&b, &one, "setup").await).contains("/config could not be read for that backup"));
    assert_eq!(std::fs::read(b.dir.join("sd/config/app.ini")).unwrap(), b"mine");
    assert_eq!(put_back(&b, &one, "setup/switch").await.unwrap().written, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn what_a_version_left_out_is_not_deleted() {
    let b = Bench::new("restore-left-out").await;
    b.put("switch/app", b"one");
    let big = b.dir.join("sd/switch/data");
    std::fs::File::create(&big).unwrap().set_len(300 << 20).unwrap();
    let one = b.run().await.made.unwrap();
    std::thread::sleep(SECOND);
    b.put("switch/data", b"small now");
    b.put("switch/app", b"number two");
    let r = put_back(&b, &one, "setup/switch").await.unwrap();
    assert_eq!((r.written, r.deleted), (1, 0));
    assert_eq!(std::fs::read(&big).unwrap(), b"small now");
}

#[test]
fn in_a_save_case_counts_and_room_is_made_first() {
    let side = |exact, files: &[(&str, &str)]| {
        let mut s = Side { exact, ..Side::default() };
        let entry = |(p, h): &(&str, &str)| Entry { path: p.to_string(), size: 1, mtime: 0, hash: Some(h.to_string()) };
        s.add(&Item { files: files.iter().map(entry).collect(), ..Item::default() }, Path::new("/b"), "", &|_| true);
        s
    };
    let (want, now) = ([("a", "1"), ("A", "2"), ("auto11", "3")], [("a", "8"), ("A", "9"), ("auto12", "4")]);
    let all = |exact| steps(&side(exact, &want), &side(exact, &now), &|_| true).unwrap();
    let put = |p: &str| Step::Put(format!("/{p}"), format!("/b/{p}").into());
    assert_eq!(all(true), [Step::Del("/auto12".into()), put("A"), put("a"), put("auto11")]);
    // On the card one file, and what is new is there before anything goes.
    assert_eq!(all(false).last(), Some(&Step::Del("/auto12".into())));
}
