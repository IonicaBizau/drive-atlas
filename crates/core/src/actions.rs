//! Safe file actions: move to Trash (never permanent delete), reveal, open.

use crate::dupes::hash;
use crate::exclude::Excluder;
use crate::index::Db;
use crate::settings::Settings;
use crate::util::{abs_path, join_rel};
use crate::walk::{self, mtime_of, WalkStats};
use anyhow::{anyhow, bail, Result};
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

#[derive(Deserialize, Serialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ItemRef {
    pub kind: Kind,
    pub id: i64,
}

#[derive(Deserialize, Serialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    File,
    Dir,
}

#[derive(Serialize, Debug, Default)]
pub struct TrashOutcome {
    pub trashed: Vec<ItemRef>,
    pub failed: Vec<(ItemRef, String)>,
    pub freed_bytes: i64,
}

struct Row {
    in_pkg: bool,
    vol: i64,
    rel: String,
    size: i64,
    mtime: i64,
    hash: Option<Vec<u8>>,
    sig: Option<Vec<u8>>,
}

fn load(db: &Db, it: ItemRef) -> Result<Row> {
    let r = match it.kind {
        Kind::File => db
            .conn
            .query_row(
                "SELECT f.volume_id, d.path, f.name, f.size, f.mtime, f.full_hash, f.pkg_id IS NOT NULL FROM files f JOIN dirs d ON d.id=f.dir_id WHERE f.id=?1",
                [it.id],
                |r| {
                    let dp: String = r.get(1)?;
                    let n: String = r.get(2)?;
                    Ok(Row { vol: r.get(0)?, rel: join_rel(&dp, &n), size: r.get(3)?, mtime: r.get(4)?, hash: r.get(5)?, sig: None, in_pkg: r.get(6)? })
                },
            )
            .optional()?,
        Kind::Dir => db
            .conn
            .query_row(
                "SELECT volume_id, path, total_size, mtime, content_hash, struct_sig, pkg_id IS NOT NULL FROM dirs WHERE id=?1",
                [it.id],
                |r| Ok(Row { vol: r.get(0)?, rel: r.get(1)?, size: r.get(2)?, mtime: r.get(3)?, hash: r.get(4)?, sig: r.get(5)?, in_pkg: r.get(6)? }),
            )
            .optional()?,
    };
    r.ok_or_else(|| anyhow!("item no longer in the index"))
}

/// Absolute path of an indexed item, if its drive is connected.
pub fn item_path(db: &Db, it: ItemRef) -> Result<PathBuf> {
    let row = load(db, it)?;
    let mounts = db.online_mounts()?;
    let m = mounts.get(&row.vol).ok_or_else(|| anyhow!("drive is not connected"))?;
    Ok(abs_path(m, &row.rel))
}

fn under(rel: &str, dir: &str) -> bool {
    dir.is_empty() || rel == dir || rel.starts_with(&format!("{dir}/"))
}

/// Move items to the Trash. Refuses to remove the last copy of a duplicate,
/// and re-checks each item against the index before touching it.
pub fn trash(db: &mut Db, settings: &Settings, items: &[ItemRef]) -> Result<TrashOutcome> {
    let mounts = db.online_mounts()?;
    let mut out = TrashOutcome::default();
    let rows: Vec<(ItemRef, Result<Row>)> = items.iter().map(|&it| (it, load(db, it))).collect();
    let removed_dirs: Vec<(i64, String)> = rows
        .iter()
        .filter(|(it, _)| it.kind == Kind::Dir)
        .filter_map(|(_, r)| r.as_ref().ok().map(|r| (r.vol, r.rel.clone())))
        .collect();
    let selected: std::collections::HashSet<ItemRef> = items.iter().copied().collect();
    let gone = |kind: Kind, id: i64, vol: i64, rel: &str| {
        selected.contains(&ItemRef { kind, id })
            || removed_dirs.iter().any(|(v, d)| *v == vol && under(rel, d))
    };

    // Survivors per duplicate group.
    let mut survivors: HashMap<(Kind, Vec<u8>), usize> = HashMap::new();
    for (it, r) in &rows {
        let Ok(r) = r else { continue };
        let Some(h) = &r.hash else { continue };
        let key = (it.kind, h.clone());
        if survivors.contains_key(&key) {
            continue;
        }
        let copies: Vec<(i64, i64, String)> = match it.kind {
            Kind::File => db
                .conn
                .prepare("SELECT f.id, f.volume_id, d.path, f.name FROM files f JOIN dirs d ON d.id=f.dir_id WHERE f.full_hash=?1 AND f.is_link=0")?
                .query_map([h], |r| {
                    let dp: String = r.get(2)?;
                    let n: String = r.get(3)?;
                    Ok((r.get(0)?, r.get(1)?, join_rel(&dp, &n)))
                })?
                .collect::<rusqlite::Result<_>>()?,
            Kind::Dir => db
                .conn
                .prepare("SELECT id, volume_id, path FROM dirs WHERE content_hash=?1")?
                .query_map([h], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                .collect::<rusqlite::Result<_>>()?,
        };
        let left = copies.iter().filter(|(id, v, rel)| !gone(it.kind, *id, *v, rel)).count();
        survivors.insert(key, left);
    }

    let excl = Excluder::new(&settings.excludes)?;
    for (it, r) in rows {
        let res = (|| -> Result<i64> {
            let r = r?;
            if r.in_pkg {
                bail!("inside a package (e.g. a Logic project or photo library) — remove the whole package instead");
            }
            if let Some(h) = &r.hash {
                if survivors.get(&(it.kind, h.clone())).copied().unwrap_or(0) == 0 {
                    bail!("refusing to remove every copy — keep at least one");
                }
            }
            let m = mounts.get(&r.vol).ok_or_else(|| anyhow!("drive is not connected"))?;
            let path = abs_path(m, &r.rel);
            verify(&path, it.kind, &r, settings, &excl)?;
            trash_path(&path)?;
            match it.kind {
                Kind::File => db.remove_file(it.id)?,
                Kind::Dir => db.remove_dir(it.id)?,
            }
            Ok(r.size)
        })();
        match res {
            Ok(sz) => {
                out.freed_bytes += sz;
                out.trashed.push(it);
            }
            Err(e) => out.failed.push((it, e.to_string())),
        }
    }
    db.refresh_groups(settings.min_dupe_size)?;
    Ok(out)
}

fn verify(path: &Path, kind: Kind, r: &Row, settings: &Settings, excl: &Excluder) -> Result<()> {
    let md = std::fs::symlink_metadata(path).map_err(|e| anyhow!("{}: {e}", path.display()))?;
    match kind {
        Kind::File => {
            if !md.is_file() || md.len() as i64 != r.size || mtime_of(&md) != r.mtime {
                bail!("file changed since it was indexed — rescan first");
            }
            if settings.verify_before_trash {
                if let Some(h) = &r.hash {
                    if &hash::full(path, md.len(), true)? != h {
                        bail!("content changed since it was indexed — rescan first");
                    }
                }
            }
        }
        Kind::Dir => {
            if !md.is_dir() {
                bail!("not a folder anymore — rescan first");
            }
            let stats = WalkStats::default();
            let tree = walk::walk(path, excl, &walk::packages(&settings.packages), &stats, &AtomicBool::new(false), settings.include_hidden, 8)?;
            let ex = stats.excluded.load(std::sync::atomic::Ordering::Relaxed);
            if ex > 0 {
                bail!("folder contains {ex} excluded sub-folder(s) (e.g. node_modules) that were never compared — remove it manually if you're sure");
            }
            if r.sig.as_deref() != Some(&tree.sig[..]) {
                bail!("folder changed since it was indexed — rescan first");
            }
        }
    }
    Ok(())
}

pub fn trash_path(path: &Path) -> Result<()> {
    #[cfg(target_os = "macos")]
    {
        use trash::macos::{DeleteMethod, TrashContextExtMacos};
        let mut ctx = trash::TrashContext::default();
        ctx.set_delete_method(DeleteMethod::NsFileManager);
        ctx.delete(path)?;
    }
    #[cfg(not(target_os = "macos"))]
    trash::delete(path)?;
    Ok(())
}

pub fn reveal(path: &Path) -> Result<()> {
    #[cfg(target_os = "macos")]
    std::process::Command::new("open").arg("-R").arg(path).spawn()?;
    #[cfg(windows)]
    std::process::Command::new("explorer").arg(format!("/select,{}", path.display())).spawn()?;
    #[cfg(all(unix, not(target_os = "macos")))]
    std::process::Command::new("xdg-open").arg(path.parent().unwrap_or(path)).spawn()?;
    Ok(())
}

pub fn open(path: &Path) -> Result<()> {
    #[cfg(target_os = "macos")]
    std::process::Command::new("open").arg(path).spawn()?;
    #[cfg(windows)]
    std::process::Command::new("cmd").args(["/C", "start", ""]).arg(path).spawn()?;
    #[cfg(all(unix, not(target_os = "macos")))]
    std::process::Command::new("xdg-open").arg(path).spawn()?;
    Ok(())
}
