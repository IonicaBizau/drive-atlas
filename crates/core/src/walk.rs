//! Parallel, metadata-only directory walk that builds an in-memory tree with
//! rolled-up sizes and a structure signature per folder.

use crate::exclude::Excluder;
use anyhow::{Context, Result};
use rayon::prelude::*;
use std::fs::{self, Metadata};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::Mutex;
use xxhash_rust::xxh3::Xxh3;

#[derive(Debug, Clone)]
pub struct FileNode {
    pub name: String,
    pub size: u64,
    pub mtime: i64,
    pub inode: u64,
}

#[derive(Debug, Clone, Default)]
pub struct DirNode {
    pub name: String,
    pub mtime: i64,
    pub files: Vec<FileNode>,
    pub dirs: Vec<DirNode>,
    pub total_size: u64,
    pub file_count: u64,
    pub dir_count: u64,
    /// A package (e.g. `Song.logicx`): behaves like one file.
    pub is_pkg: bool,
    /// Hash of the sorted children `(name, size)` / `(name, child sig)`. The
    /// folder's own name is not included, so renamed copies still match.
    pub sig: [u8; 16],
}

#[derive(Default)]
pub struct WalkStats {
    pub files: AtomicU64,
    pub dirs: AtomicU64,
    pub bytes: AtomicU64,
    pub errors: AtomicU64,
    pub excluded: AtomicU64,
    pub current: Mutex<String>,
}

/// Lower-case folder extensions that make a folder a package.
pub type Packages = std::collections::HashSet<String>;

pub fn packages(list: &[String]) -> Packages {
    list.iter().map(|s| s.trim().trim_start_matches('.').to_lowercase()).filter(|s| !s.is_empty()).collect()
}

pub fn is_pkg_name(pkgs: &Packages, name: &str) -> bool {
    !pkgs.is_empty() && {
        let e = crate::util::ext_of(name);
        !e.is_empty() && pkgs.contains(&e)
    }
}

pub struct WalkCtx<'a> {
    pub excl: &'a Excluder,
    pub pkgs: &'a Packages,
    pub stats: &'a WalkStats,
    pub cancel: &'a AtomicBool,
    pub include_hidden: bool,
    root_dev: Option<u64>,
}

#[cfg(unix)]
fn dev_of(md: &Metadata) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    Some(md.dev())
}
#[cfg(not(unix))]
fn dev_of(_md: &Metadata) -> Option<u64> {
    None
}

#[cfg(unix)]
fn inode_of(md: &Metadata) -> u64 {
    use std::os::unix::fs::MetadataExt;
    md.ino()
}
#[cfg(not(unix))]
fn inode_of(_md: &Metadata) -> u64 {
    0
}

#[cfg(unix)]
pub fn mtime_of(md: &Metadata) -> i64 {
    use std::os::unix::fs::MetadataExt;
    md.mtime()
}
#[cfg(not(unix))]
pub fn mtime_of(md: &Metadata) -> i64 {
    md.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Structure signature shared by the walker and the index (when recomputing ancestors).
/// `files` and `dirs` must each be sorted by name (byte order).
pub fn struct_sig<'a>(
    files: impl Iterator<Item = (&'a str, u64)>,
    dirs: impl Iterator<Item = (&'a str, &'a [u8])>,
) -> [u8; 16] {
    let mut h = Xxh3::new();
    for (name, size) in files {
        h.update(b"f");
        h.update(name.as_bytes());
        h.update(&[0]);
        h.update(&size.to_le_bytes());
    }
    for (name, sig) in dirs {
        h.update(b"d");
        h.update(name.as_bytes());
        h.update(&[0]);
        h.update(sig);
    }
    h.digest128().to_le_bytes()
}

impl DirNode {
    fn finish(&mut self) {
        self.files.sort_unstable_by(|a, b| a.name.cmp(&b.name));
        self.dirs.sort_unstable_by(|a, b| a.name.cmp(&b.name));
        let fsize: u64 = self.files.iter().map(|f| f.size).sum();
        self.total_size = fsize + self.dirs.iter().map(|d| d.total_size).sum::<u64>();
        self.file_count =
            self.files.len() as u64 + self.dirs.iter().map(|d| d.file_count).sum::<u64>();
        self.dir_count = self.dirs.len() as u64 + self.dirs.iter().map(|d| d.dir_count).sum::<u64>();
        self.sig = struct_sig(
            self.files.iter().map(|f| (f.name.as_str(), f.size)),
            self.dirs.iter().map(|d| (d.name.as_str(), &d.sig[..])),
        );
    }
}

/// Walk `root` with `threads` worker threads. Never crosses into other file systems.
pub fn walk(
    root: &Path,
    excl: &Excluder,
    pkgs: &Packages,
    stats: &WalkStats,
    cancel: &AtomicBool,
    include_hidden: bool,
    threads: usize,
) -> Result<DirNode> {
    let md = fs::metadata(root).with_context(|| format!("cannot read {}", root.display()))?;
    anyhow::ensure!(md.is_dir(), "{} is not a folder", root.display());
    let ctx = WalkCtx { excl, pkgs, stats, cancel, include_hidden, root_dev: dev_of(&md) };
    let name = root
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(threads.max(1))
        .stack_size(32 << 20)
        .build()?;
    let root = root.to_path_buf();
    Ok(pool.install(|| walk_dir(&ctx, root, name, mtime_of(&md), false)))
}

fn walk_dir(ctx: &WalkCtx, path: PathBuf, name: String, mtime: i64, in_pkg: bool) -> DirNode {
    let is_pkg = !in_pkg && is_pkg_name(ctx.pkgs, &name);
    let mut node = DirNode { name, mtime, is_pkg, ..Default::default() };
    if ctx.cancel.load(Relaxed) {
        return node;
    }
    let rd = match fs::read_dir(&path) {
        Ok(r) => r,
        Err(_) => {
            ctx.stats.errors.fetch_add(1, Relaxed);
            return node;
        }
    };
    let mut entries = Vec::new();
    for e in rd {
        match e {
            Ok(e) => entries.push(e),
            Err(_) => {
                ctx.stats.errors.fetch_add(1, Relaxed);
            }
        }
    }
    let names: Vec<String> =
        entries.iter().map(|e| e.file_name().to_string_lossy().into_owned()).collect();

    let mut subdirs = Vec::new();
    let mut bytes = 0u64;
    for (e, n) in entries.iter().zip(names.iter()) {
        if !ctx.include_hidden && n.starts_with('.') {
            continue;
        }
        let ft = match e.file_type() {
            Ok(t) => t,
            Err(_) => {
                ctx.stats.errors.fetch_add(1, Relaxed);
                continue;
            }
        };
        if ft.is_symlink() {
            continue;
        }
        if ft.is_dir() {
            let child = e.path();
            if ctx.excl.excluded_dir(n, &child, &names) {
                ctx.stats.excluded.fetch_add(1, Relaxed);
                continue;
            }
            let md = match e.metadata() {
                Ok(m) => m,
                Err(_) => {
                    ctx.stats.errors.fetch_add(1, Relaxed);
                    continue;
                }
            };
            if let (Some(root), Some(d)) = (ctx.root_dev, dev_of(&md)) {
                if root != d {
                    continue; // another mounted volume
                }
            }
            subdirs.push((child, n.clone(), mtime_of(&md)));
        } else if ft.is_file() {
            match e.metadata() {
                Ok(md) => {
                    bytes += md.len();
                    node.files.push(FileNode {
                        name: n.clone(),
                        size: md.len(),
                        mtime: mtime_of(&md),
                        inode: inode_of(&md),
                    });
                }
                Err(_) => {
                    ctx.stats.errors.fetch_add(1, Relaxed);
                }
            }
        }
    }
    ctx.stats.files.fetch_add(node.files.len() as u64, Relaxed);
    ctx.stats.bytes.fetch_add(bytes, Relaxed);
    ctx.stats.dirs.fetch_add(1, Relaxed);
    if let Ok(mut c) = ctx.stats.current.try_lock() {
        c.clear();
        c.push_str(&path.to_string_lossy());
    }
    drop(entries);

    node.dirs = subdirs
        .into_par_iter()
        .map(|(p, n, m)| walk_dir(ctx, p, n, m, in_pkg || is_pkg))
        .collect();
    node.finish();
    node
}
