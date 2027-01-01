//! What follows a finished backup: the console hears which saves are in it, for its screen, and the pictures of the
//! games come along. None of it matters to the backup: an older helper knows neither call, and a console that has gone
//! away hears it the next time.
use std::path::{Path, PathBuf};
use std::time::Duration;

use ava1::wire::Message;

use crate::client::{call, read, this_computer, Client};
use crate::ns2_gen::{self, BackupDone, CoverRef, GameCover, SavedState};
use crate::Res;

const COVERS: &str = ".covers";
const LONGEST: Duration = Duration::from_secs(30);
const LARGEST: usize = 1 << 20;

/// A save on the console, and which state of it the backup has.
pub(crate) struct Kept {
    pub save_id: u64,
    pub title_id: u64,
    pub commit: Option<u64>,
}

/// Where the picture of a game is, beside the versions: `title` is its number, 16 hex digits.
pub fn cover(root: &Path, title: &str) -> Option<PathBuf> {
    let ok = title.len() == 16 && title.bytes().all(|b| b.is_ascii_hexdigit());
    ok.then(|| root.join(COVERS).join(format!("{}.jpg", title.to_uppercase())))
}

pub(crate) async fn after(c: &Client, root: &Path, kept: &[Kept]) {
    let _ = tokio::time::timeout(LONGEST, tell(c, root, kept)).await;
}

async fn tell(c: &Client, root: &Path, kept: &[Kept]) -> Res<()> {
    let s = c.session().await?;
    let saves = kept.iter().filter_map(|k| Some(SavedState { save_id: k.save_id, commit: k.commit? })).collect();
    call(&s, ns2_gen::METHOD_BACKUP_DONE, &BackupDone { computer: this_computer().into(), saves }.to_bytes()?).await?;
    for k in kept {
        let Some(to) = cover(root, &format!("{:016X}", k.title_id)).filter(|p| !p.exists()) else { continue };
        let (mut all, mut size) = (vec![], 1);
        while all.len() < size {
            let r: GameCover = read(&call(&s, ns2_gen::METHOD_GAME_COVER, &CoverRef { title_id: k.title_id, at: all.len() as u32 }.to_bytes()?).await?)?;
            size = r.size as usize;
            if r.part.is_empty() || size > LARGEST {
                break;
            }
            all.extend(r.part);
        }
        if all.len() == size && all.starts_with(&[0xff, 0xd8, 0xff]) {
            std::fs::create_dir_all(root.join(COVERS))?;
            let new = to.with_extension("new");
            std::fs::write(&new, all)?;
            std::fs::rename(new, to)?;
        }
    }
    s.close().await;
    Ok(())
}
