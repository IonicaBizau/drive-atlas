//! Orchestrates an index run: resolve volumes, walk every volume concurrently
//! (one pool per drive), write the trees, then optionally find duplicates.

use crate::dupes::{self, DupeReport};
use crate::exclude::Excluder;
use crate::index::{Db, WriteStats};
use crate::progress::Progress;
use crate::settings::Settings;
use crate::volumes::{self, VolumeInfo};
use crate::walk::{self, WalkStats};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Default, Deserialize)]
pub struct ScanRequest {
    pub roots: Vec<PathBuf>,
    /// Override `settings.find_dupes_after_scan`.
    #[serde(default)]
    pub find_dupes: Option<bool>,
    /// Treat all roots as living on this volume (tests, plain folders).
    #[serde(skip)]
    pub volume_override: Option<VolumeInfo>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct ScanReport {
    pub files: u64,
    pub dirs: u64,
    pub bytes: u64,
    pub errors: u64,
    pub excluded: u64,
    pub walk_ms: u64,
    pub total_ms: u64,
    pub cancelled: bool,
    pub changes: WriteStats,
    pub dupes: Option<DupeReport>,
}

struct Job {
    vol: VolumeInfo,
    roots: Vec<(PathBuf, String)>,
}

pub fn run(
    db_path: &Path,
    settings: &Settings,
    req: &ScanRequest,
    progress: &(dyn Fn(Progress) + Sync),
    cancel: &AtomicBool,
) -> Result<ScanReport> {
    let t0 = Instant::now();
    let excl = Excluder::new(&settings.excludes)?;
    let pkgs = walk::packages(&settings.packages);

    // Folder-based volumes ("--as-volume") already in the index: a root inside
    // one of them belongs to it, not to the physical disk underneath.
    let folder_vols: Vec<VolumeInfo> = Db::open(db_path)?
        .volumes()?
        .into_iter()
        .filter(|v| v.key.starts_with("path:"))
        .map(|v| VolumeInfo::for_folder(Path::new(&v.mount_point), &v.label))
        .collect();

    // Resolve roots → volumes, dropping roots nested inside other roots.
    let mut jobs: BTreeMap<String, Job> = BTreeMap::new();
    for r in &req.roots {
        let canon = std::fs::canonicalize(r)?;
        let known = folder_vols
            .iter()
            .filter(|v| canon.starts_with(&v.mount_point))
            .max_by_key(|v| v.mount_point.as_os_str().len());
        let (vol, rel) = match (&req.volume_override, known) {
            (Some(v), _) => (v.clone(), volumes::rel_within(&v.mount_point, &canon)),
            (None, Some(v)) => (v.clone(), volumes::rel_within(&v.mount_point, &canon)),
            (None, None) => volumes::locate(&canon)?,
        };
        jobs.entry(vol.key.clone())
            .or_insert_with(|| Job { vol, roots: Vec::new() })
            .roots
            .push((canon, rel));
    }
    for job in jobs.values_mut() {
        job.roots.sort_by(|a, b| a.1.cmp(&b.1));
        let mut kept: Vec<(PathBuf, String)> = Vec::new();
        for (p, rel) in job.roots.drain(..) {
            let nested = kept
                .iter()
                .any(|(_, k)| k.is_empty() || *k == rel || rel.starts_with(&format!("{k}/")));
            if !nested {
                kept.push((p, rel));
            }
        }
        job.roots = kept;
    }

    let db = Mutex::new(Db::open(db_path)?);
    let mut vol_ids = BTreeMap::new();
    for (k, j) in &jobs {
        vol_ids.insert(k.clone(), db.lock().unwrap().upsert_volume(&j.vol)?);
    }

    // How many files these roots had last time: lets the UI show a real percentage.
    let mut expected_files = 0u64;
    {
        let d = db.lock().unwrap();
        for (k, j) in &jobs {
            for (_, rel) in &j.roots {
                let n: Option<i64> = d
                    .conn
                    .query_row(
                        "SELECT file_count FROM dirs WHERE volume_id=?1 AND path=?2",
                        rusqlite::params![vol_ids[k], rel],
                        |r| r.get(0),
                    )
                    .ok();
                expected_files += n.unwrap_or(0) as u64;
            }
        }
    }

    let stats = WalkStats::default();
    let walking = AtomicBool::new(true);
    let mut first_err: Option<anyhow::Error> = None;
    let errors = Mutex::new(Vec::<anyhow::Error>::new());
    let walk_ms = Mutex::new(0u64);
    let changes = Mutex::new(WriteStats::default());

    std::thread::scope(|s| {
        s.spawn(|| {
            while walking.load(Relaxed) {
                progress(Progress::Walk {
                    files: stats.files.load(Relaxed),
                    dirs: stats.dirs.load(Relaxed),
                    bytes: stats.bytes.load(Relaxed),
                    errors: stats.errors.load(Relaxed),
                    expected_files,
                    current: stats.current.lock().map(|c| c.clone()).unwrap_or_default(),
                    elapsed_ms: t0.elapsed().as_millis() as u64,
                });
                std::thread::sleep(Duration::from_millis(120));
            }
        });
        let handles: Vec<_> = jobs
            .iter()
            .map(|(key, job)| {
                let vol_id = vol_ids[key];
                let (db, stats, excl, errors, walk_ms, changes, pkgs) =
                    (&db, &stats, &excl, &errors, &walk_ms, &changes, &pkgs);
                s.spawn(move || {
                    let threads = match job.vol.is_ssd {
                        Some(false) => settings.hdd_threads,
                        _ => settings.ssd_threads,
                    };
                    let mut wrote = false;
                    for (abs, rel) in &job.roots {
                        let tree = walk::walk(abs, excl, pkgs, stats, cancel, settings.include_hidden, threads);
                        {
                            let mut w = walk_ms.lock().unwrap();
                            *w = (*w).max(t0.elapsed().as_millis() as u64);
                        }
                        if cancel.load(Relaxed) {
                            return; // never replace good data with a partial walk
                        }
                        if !abs.is_dir() {
                            errors.lock().unwrap().push(anyhow::anyhow!(
                                "{} disappeared during the scan (drive disconnected?) — its index was left unchanged",
                                abs.display()
                            ));
                            continue;
                        }
                        match tree {
                            Ok(tree) => {
                                progress(Progress::Writing {
                                    volume: job.vol.label.clone(),
                                    files: tree.file_count,
                                });
                                let r = {
                                    let mut d = db.lock().unwrap();
                                    d.write_tree(vol_id, &job.vol.label, rel, &tree)
                                        .and_then(|w| d.add_root(vol_id, rel).map(|_| w))
                                };
                                match r {
                                    Ok(w) => {
                                        wrote = true;
                                        let mut c = changes.lock().unwrap();
                                        c.files_added += w.files_added;
                                        c.files_changed += w.files_changed;
                                        c.files_removed += w.files_removed;
                                        c.dirs_added += w.dirs_added;
                                        c.dirs_changed += w.dirs_changed;
                                        c.dirs_removed += w.dirs_removed;
                                        c.dirs_kept += w.dirs_kept;
                                    }
                                    Err(e) => errors.lock().unwrap().push(e),
                                }
                            }
                            Err(e) => errors.lock().unwrap().push(e),
                        }
                    }
                    if wrote {
                        let used = job.vol.total_bytes.saturating_sub(job.vol.free_bytes);
                        let _ = db.lock().unwrap().record_history(vol_id, used);
                    }
                })
            })
            .collect();
        for h in handles {
            let _ = h.join();
        }
        walking.store(false, Relaxed);
    });
    if let Some(e) = errors.into_inner().unwrap().into_iter().next() {
        first_err = Some(e);
    }
    if let Some(e) = first_err {
        return Err(e);
    }

    let mut report = ScanReport {
        files: stats.files.load(Relaxed),
        dirs: stats.dirs.load(Relaxed),
        bytes: stats.bytes.load(Relaxed),
        errors: stats.errors.load(Relaxed),
        excluded: stats.excluded.load(Relaxed),
        walk_ms: *walk_ms.lock().unwrap(),
        cancelled: cancel.load(Relaxed),
        changes: changes.into_inner().unwrap(),
        ..Default::default()
    };

    let mut db = db.into_inner().unwrap();
    if !report.cancelled {
        if req.find_dupes.unwrap_or(settings.find_dupes_after_scan) {
            report.dupes = Some(dupes::run(&mut db, settings, progress, cancel)?);
        } else {
            db.refresh_groups(settings.min_dupe_size)?;
        }
    }
    report.cancelled = cancel.load(Relaxed);
    report.total_ms = t0.elapsed().as_millis() as u64;
    Ok(report)
}
