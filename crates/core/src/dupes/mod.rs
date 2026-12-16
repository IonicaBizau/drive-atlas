//! Duplicate detection on top of the index: size → partial hash → full hash,
//! then Merkle-style folder hashes. Hashes are cached in the index, so only
//! new or changed files are ever read again.

pub mod dirhash;
pub mod hash;

use crate::index::Db;
use crate::progress::Progress;
use crate::settings::Settings;
use crate::util::abs_path;
use anyhow::Result;
use rayon::prelude::*;
use rusqlite::params;
use serde::Serialize;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Default, Serialize)]
pub struct DupeReport {
    pub candidates: u64,
    pub hashed_files: u64,
    pub hashed_bytes: u64,
    pub file_groups: u64,
    pub dir_groups: u64,
    pub wasted_bytes: u64,
    pub elapsed_ms: u64,
}

struct Cand {
    id: i64,
    vol: i64,
    size: u64,
    inode: u64,
    partial: Option<Vec<u8>>,
    full: Option<Vec<u8>>,
    path: Option<PathBuf>,
    /// Index of the representative when this is a hard link to another candidate.
    link_of: Option<usize>,
    dirty: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Pass {
    Partial,
    Full,
}

pub fn run(
    db: &mut Db,
    settings: &Settings,
    progress: &(dyn Fn(Progress) + Sync),
    cancel: &AtomicBool,
) -> Result<DupeReport> {
    let t0 = Instant::now();
    let mut report = DupeReport::default();
    let mounts = db.online_mounts()?;
    let ssd: HashMap<i64, bool> = db
        .volumes()?
        .into_iter()
        .map(|v| (v.id, v.is_ssd.unwrap_or(true)))
        .collect();

    // Empty files all share one hash; no I/O needed.
    db.conn.execute(
        "UPDATE files SET partial_hash=?1, full_hash=?2 WHERE size=0 AND full_hash IS NULL",
        params![&hash::empty_full()[..16], hash::empty_full()],
    )?;

    // Folders that might be duplicates (same structure signature as another folder):
    // all their files are hashed so folder comparison is exact, however small.
    db.conn.execute_batch(
        "CREATE TEMP TABLE IF NOT EXISTS cand_sig_dirs(id INTEGER PRIMARY KEY); DELETE FROM cand_sig_dirs;
         INSERT INTO cand_sig_dirs SELECT id FROM dirs WHERE total_size>0 AND struct_sig IN
           (SELECT struct_sig FROM dirs WHERE total_size>0 GROUP BY struct_sig HAVING COUNT(*)>1);",
    )?;
    let min = settings.min_dupe_size.max(1) as i64;

    // Candidates: files whose size is shared with at least one other candidate.
    let mut cands: Vec<Cand> = Vec::new();
    {
        let mut st = db.conn.prepare(
            "WITH c AS (SELECT id, size FROM files
                        WHERE size>0 AND ((size>=?1 AND pkg_id IS NULL) OR dir_id IN (SELECT id FROM cand_sig_dirs))),
                  s AS (SELECT size FROM c GROUP BY size HAVING COUNT(*)>1)
             SELECT f.id, f.volume_id, f.size, f.inode, f.partial_hash, f.full_hash, d.path, f.name
             FROM c JOIN files f ON f.id=c.id JOIN dirs d ON d.id=f.dir_id
             WHERE c.size IN (SELECT size FROM s)
             ORDER BY f.volume_id, d.path, f.name",
        )?;
        let mut rows = st.query([min])?;
        while let Some(r) = rows.next()? {
            let vol: i64 = r.get(1)?;
            let dpath: String = r.get(6)?;
            let name: String = r.get(7)?;
            cands.push(Cand {
                id: r.get(0)?,
                vol,
                size: r.get::<_, i64>(2)? as u64,
                inode: r.get::<_, i64>(3)? as u64,
                partial: r.get(4)?,
                full: r.get(5)?,
                path: mounts.get(&vol).map(|m| abs_path(m, &crate::util::join_rel(&dpath, &name))),
                link_of: None,
                dirty: false,
            });
        }
    }
    report.candidates = cands.len() as u64;

    // Hard links are the same file, never duplicates of each other.
    let mut seen: HashMap<(i64, u64), usize> = HashMap::new();
    #[allow(clippy::needless_range_loop)] // `cands[i]` is mutated in the loop
    for i in 0..cands.len() {
        if cands[i].inode != 0 {
            if let Some(&rep) = seen.get(&(cands[i].vol, cands[i].inode)) {
                cands[i].link_of = Some(rep);
            } else {
                seen.insert((cands[i].vol, cands[i].inode), i);
            }
        }
    }

    // Pass 1: partial hashes for every size group with ≥2 distinct files.
    let mut by_size: HashMap<u64, Vec<usize>> = HashMap::new();
    for (i, c) in cands.iter().enumerate() {
        if c.link_of.is_none() {
            by_size.entry(c.size).or_default().push(i);
        }
    }
    let need: Vec<usize> = by_size
        .values()
        .filter(|g| g.len() > 1)
        .flatten()
        .copied()
        .filter(|&i| cands[i].partial.is_none() && cands[i].path.is_some())
        .collect();
    hash_pass(&mut cands, need, Pass::Partial, &ssd, settings, progress, cancel, &mut report);
    save(db, &mut cands, false)?;

    // Pass 2: full hashes where size + partial still collide.
    let mut by_partial: HashMap<(u64, &[u8]), Vec<usize>> = HashMap::new();
    for (i, c) in cands.iter().enumerate() {
        if c.link_of.is_none() {
            if let Some(p) = &c.partial {
                by_partial.entry((c.size, p.as_slice())).or_default().push(i);
            }
        }
    }
    let need: Vec<usize> = by_partial
        .values()
        .filter(|g| g.len() > 1)
        .flatten()
        .copied()
        .filter(|&i| cands[i].full.is_none() && cands[i].path.is_some())
        .collect();
    drop(by_partial);
    if !cancel.load(Relaxed) {
        hash_pass(&mut cands, need, Pass::Full, &ssd, settings, progress, cancel, &mut report);
    }

    // Hard links inherit their representative's hashes.
    for i in 0..cands.len() {
        if let Some(rep) = cands[i].link_of {
            let (p, f) = (cands[rep].partial.clone(), cands[rep].full.clone());
            if cands[i].partial != p || cands[i].full != f {
                cands[i].partial = p;
                cands[i].full = f;
                cands[i].dirty = true;
            }
        }
    }

    // Write hashes back.
    save(db, &mut cands, true)?;
    drop(cands);

    if !cancel.load(Relaxed) {
        progress(Progress::Folders);
        dirhash::compute(db)?;
    }
    db.refresh_groups(settings.min_dupe_size)?;

    let (fg, dg, wasted): (i64, i64, i64) = db.conn.query_row(
        "SELECT COALESCE(SUM(kind='file'),0), COALESCE(SUM(kind='dir'),0), COALESCE(SUM(wasted),0) FROM dupe_groups",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    report.file_groups = fg as u64;
    report.dir_groups = dg as u64;
    report.wasted_bytes = wasted as u64;
    report.elapsed_ms = t0.elapsed().as_millis() as u64;
    Ok(report)
}

/// Persist new hashes right away so cancelling or crashing never loses work.
fn save(db: &mut Db, cands: &mut [Cand], links: bool) -> Result<()> {
    let tx = db.conn.transaction()?;
    if links {
        tx.execute("UPDATE files SET is_link=0 WHERE is_link=1", [])?;
    }
    {
        let mut up = tx.prepare("UPDATE files SET partial_hash=?2, full_hash=?3 WHERE id=?1")?;
        let mut link = tx.prepare("UPDATE files SET is_link=1 WHERE id=?1")?;
        for c in cands.iter_mut() {
            if c.dirty {
                up.execute(params![c.id, c.partial, c.full])?;
                c.dirty = false;
            }
            if links && c.link_of.is_some() {
                link.execute([c.id])?;
            }
        }
    }
    tx.commit()?;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn hash_pass(
    cands: &mut [Cand],
    need: Vec<usize>,
    pass: Pass,
    ssd: &HashMap<i64, bool>,
    settings: &Settings,
    progress: &(dyn Fn(Progress) + Sync),
    cancel: &AtomicBool,
    report: &mut DupeReport,
) {
    if need.is_empty() {
        return;
    }
    let files_total = need.len() as u64;
    let bytes_total: u64 = need
        .iter()
        .map(|&i| match pass {
            Pass::Partial => cands[i].size.min(3 * hash::BLOCK),
            Pass::Full => cands[i].size,
        })
        .sum();
    let files_done = AtomicU64::new(0);
    let bytes_done = AtomicU64::new(0);
    let finished = AtomicBool::new(false);
    let phase = match pass {
        Pass::Partial => "Quick fingerprints",
        Pass::Full => "Full content hashes",
    };
    let t0 = Instant::now();

    // One worker pool per volume so drives are read concurrently, each in path order.
    let mut per_vol: HashMap<i64, Vec<usize>> = HashMap::new();
    for i in need {
        per_vol.entry(cands[i].vol).or_default().push(i);
    }
    let shared: &[Cand] = cands;
    type HashResult = std::io::Result<(Vec<u8>, Option<Vec<u8>>)>;
    let results: Vec<(usize, HashResult)> =
        std::thread::scope(|s| {
            s.spawn(|| {
                while !finished.load(Relaxed) {
                    progress(Progress::Hash {
                        phase: phase.into(),
                        files_done: files_done.load(Relaxed),
                        files_total,
                        bytes_done: bytes_done.load(Relaxed),
                        bytes_total,
                        elapsed_ms: t0.elapsed().as_millis() as u64,
                    });
                    std::thread::sleep(Duration::from_millis(150));
                }
            });
            let handles: Vec<_> = per_vol
                .into_iter()
                .map(|(vol, idxs)| {
                    let is_ssd = *ssd.get(&vol).unwrap_or(&true);
                    let threads = if is_ssd { settings.ssd_threads } else { settings.hdd_threads };
                    let (files_done, bytes_done) = (&files_done, &bytes_done);
                    s.spawn(move || {
                        let pool = rayon::ThreadPoolBuilder::new()
                            .num_threads(threads.max(1))
                            .stack_size(16 << 20)
                            .build()
                            .expect("thread pool");
                        let (huge, rest): (Vec<usize>, Vec<usize>) = idxs
                            .into_iter()
                            .partition(|&i| pass == Pass::Full && shared[i].size >= hash::HUGE);
                        pool.install(|| {
                            let one = |i: usize, parallel: bool| {
                                    let c = &shared[i];
                                    let path = c.path.as_ref().unwrap();
                                    let r = if cancel.load(Relaxed) {
                                        Err(std::io::Error::new(std::io::ErrorKind::Interrupted, "cancelled"))
                                    } else {
                                        match pass {
                                            Pass::Partial => hash::partial(path, c.size),
                                            Pass::Full => hash::full(path, c.size, parallel && is_ssd)
                                                .map(|f| (Vec::new(), Some(f))),
                                        }
                                    };
                                    files_done.fetch_add(1, Relaxed);
                                    bytes_done.fetch_add(
                                        match pass {
                                            Pass::Partial => c.size.min(3 * hash::BLOCK),
                                            Pass::Full => c.size,
                                        },
                                        Relaxed,
                                    );
                                    (i, r)
                            };
                            let mut out: Vec<_> =
                                rest.par_iter().with_max_len(1).map(|&i| one(i, false)).collect();
                            out.extend(huge.iter().map(|&i| one(i, true)));
                            out
                        })
                    })
                })
                .collect();
            let out = handles.into_iter().flat_map(|h| h.join().unwrap()).collect();
            finished.store(true, Relaxed);
            out
        });

    for (i, r) in results {
        if let Ok((p, f)) = r {
            let c = &mut cands[i];
            report.hashed_files += 1;
            report.hashed_bytes += match pass {
                Pass::Partial => c.size.min(3 * hash::BLOCK),
                Pass::Full => c.size,
            };
            if pass == Pass::Partial {
                c.partial = Some(p);
            }
            if f.is_some() {
                c.full = f;
            }
            c.dirty = true;
        }
    }
}
