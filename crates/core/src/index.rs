//! Persistent SQLite index: volumes, folders (with rolled-up sizes) and files.

use crate::util::{ext_of, join_rel, now_secs, subtree_prefix};
use crate::volumes::{self, VolumeInfo};
use crate::walk::{struct_sig, DirNode};
use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub fn data_dir() -> PathBuf {
    directories::ProjectDirs::from("", "", "DriveAtlas")
        .map(|p| p.data_dir().to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Disposable data (thumbnails): ~/Library/Caches/DriveAtlas, %LOCALAPPDATA%, ~/.cache.
pub fn cache_dir() -> PathBuf {
    directories::ProjectDirs::from("", "", "DriveAtlas")
        .map(|p| p.cache_dir().to_path_buf())
        .unwrap_or_else(|| std::env::temp_dir().join("DriveAtlas"))
}

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS volumes(
  id INTEGER PRIMARY KEY,
  key TEXT NOT NULL UNIQUE,
  label TEXT NOT NULL,
  mount_point TEXT NOT NULL,
  fs_type TEXT NOT NULL DEFAULT '',
  total_bytes INTEGER NOT NULL DEFAULT 0,
  free_bytes INTEGER NOT NULL DEFAULT 0,
  is_ssd INTEGER,
  removable INTEGER NOT NULL DEFAULT 0,
  last_seen INTEGER NOT NULL DEFAULT 0,
  last_scan INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS dirs(
  id INTEGER PRIMARY KEY,
  volume_id INTEGER NOT NULL,
  parent_id INTEGER,
  path TEXT NOT NULL,
  name TEXT NOT NULL,
  depth INTEGER NOT NULL,
  mtime INTEGER NOT NULL DEFAULT 0,
  total_size INTEGER NOT NULL DEFAULT 0,
  file_count INTEGER NOT NULL DEFAULT 0,
  dir_count INTEGER NOT NULL DEFAULT 0,
  struct_sig BLOB,
  content_hash BLOB,
  in_dup INTEGER NOT NULL DEFAULT 0,
  is_pkg INTEGER NOT NULL DEFAULT 0,
  pkg_id INTEGER,
  ext TEXT NOT NULL DEFAULT ''
);
CREATE UNIQUE INDEX IF NOT EXISTS dirs_vol_path ON dirs(volume_id, path);
CREATE INDEX IF NOT EXISTS dirs_parent ON dirs(parent_id);
CREATE INDEX IF NOT EXISTS dirs_content ON dirs(content_hash) WHERE content_hash IS NOT NULL;
CREATE INDEX IF NOT EXISTS dirs_size ON dirs(total_size);
CREATE TABLE IF NOT EXISTS files(
  id INTEGER PRIMARY KEY,
  volume_id INTEGER NOT NULL,
  dir_id INTEGER NOT NULL,
  name TEXT NOT NULL,
  ext TEXT NOT NULL,
  size INTEGER NOT NULL,
  mtime INTEGER NOT NULL,
  inode INTEGER NOT NULL,
  partial_hash BLOB,
  full_hash BLOB,
  is_link INTEGER NOT NULL DEFAULT 0,
  pkg_id INTEGER
);
CREATE INDEX IF NOT EXISTS files_dir ON files(dir_id);
CREATE INDEX IF NOT EXISTS files_size ON files(size);
CREATE INDEX IF NOT EXISTS files_full ON files(full_hash) WHERE full_hash IS NOT NULL;
CREATE VIRTUAL TABLE IF NOT EXISTS names_fts USING fts5(name, tokenize='trigram', content='', contentless_delete=1);
CREATE TABLE IF NOT EXISTS dupe_groups(
  kind TEXT NOT NULL,
  hash BLOB NOT NULL,
  size INTEGER NOT NULL,
  n INTEGER NOT NULL,
  covered INTEGER NOT NULL,
  wasted INTEGER NOT NULL,
  name TEXT NOT NULL,
  ext TEXT NOT NULL DEFAULT '',
  file_count INTEGER NOT NULL DEFAULT 1,
  PRIMARY KEY(kind, hash)
);
CREATE INDEX IF NOT EXISTS dupe_groups_wasted ON dupe_groups(kind, wasted);
CREATE TABLE IF NOT EXISTS meta(key TEXT PRIMARY KEY, value TEXT);
CREATE TABLE IF NOT EXISTS history(
  volume_id INTEGER NOT NULL,
  ts INTEGER NOT NULL,
  indexed_bytes INTEGER NOT NULL,
  files INTEGER NOT NULL,
  used_bytes INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS history_vol ON history(volume_id, ts);
CREATE TABLE IF NOT EXISTS roots(volume_id INTEGER NOT NULL, path TEXT NOT NULL, PRIMARY KEY(volume_id, path));
"#;

#[derive(Serialize, Clone, Debug)]
pub struct VolumeRow {
    pub id: i64,
    pub key: String,
    pub label: String,
    pub mount_point: String,
    pub fs_type: String,
    pub total_bytes: i64,
    pub free_bytes: i64,
    pub is_ssd: Option<bool>,
    pub removable: bool,
    pub last_seen: i64,
    pub last_scan: i64,
}

pub struct Db {
    pub conn: Connection,
}

#[derive(Serialize, Clone, Debug)]
pub struct HistoryPoint {
    pub volume_id: i64,
    pub ts: i64,
    pub indexed_bytes: i64,
    pub files: i64,
    pub used_bytes: i64,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct WriteStats {
    pub files_added: u64,
    pub files_changed: u64,
    pub files_removed: u64,
    pub dirs_added: u64,
    pub dirs_changed: u64,
    pub dirs_removed: u64,
    /// Folders that could not be read and were left as previously indexed.
    pub dirs_kept: u64,
}


impl Db {
    pub fn default_path() -> PathBuf {
        data_dir().join("index.db")
    }

    pub fn open(path: &Path) -> Result<Db> {
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d)?;
        }
        let conn = Connection::open(path)?;
        conn.busy_timeout(std::time::Duration::from_secs(30))?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA temp_store=MEMORY;
             PRAGMA cache_size=-262144; PRAGMA mmap_size=1073741824;",
        )?;
        conn.execute_batch(SCHEMA)?;
        migrate(&conn)?;
        Ok(Db { conn })
    }

    pub fn open_default() -> Result<Db> {
        Db::open(&Self::default_path())
    }

    pub fn upsert_volume(&self, v: &VolumeInfo) -> Result<i64> {
        let id = self.conn.query_row(
            "INSERT INTO volumes(key,label,mount_point,fs_type,total_bytes,free_bytes,is_ssd,removable,last_seen)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)
             ON CONFLICT(key) DO UPDATE SET label=excluded.label, mount_point=excluded.mount_point,
               fs_type=excluded.fs_type, total_bytes=excluded.total_bytes, free_bytes=excluded.free_bytes,
               is_ssd=excluded.is_ssd, removable=excluded.removable, last_seen=excluded.last_seen
             RETURNING id",
            params![
                v.key,
                v.label,
                v.mount_point.to_string_lossy(),
                v.fs_type,
                v.total_bytes as i64,
                v.free_bytes as i64,
                v.is_ssd,
                v.removable,
                now_secs()
            ],
            |r| r.get(0),
        )?;
        Ok(id)
    }

    pub fn volumes(&self) -> Result<Vec<VolumeRow>> {
        let mut st = self.conn.prepare(
            "SELECT id,key,label,mount_point,fs_type,total_bytes,free_bytes,is_ssd,removable,last_seen,last_scan
             FROM volumes ORDER BY label",
        )?;
        let rows = st
            .query_map([], |r| {
                Ok(VolumeRow {
                    id: r.get(0)?,
                    key: r.get(1)?,
                    label: r.get(2)?,
                    mount_point: r.get(3)?,
                    fs_type: r.get(4)?,
                    total_bytes: r.get(5)?,
                    free_bytes: r.get(6)?,
                    is_ssd: r.get(7)?,
                    removable: r.get(8)?,
                    last_seen: r.get(9)?,
                    last_scan: r.get(10)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Indexed volumes that are reachable right now, with their current mount point.
    pub fn online_mounts(&self) -> Result<HashMap<i64, PathBuf>> {
        let mounted: HashMap<String, VolumeInfo> =
            volumes::list_all().into_iter().map(|v| (v.key.clone(), v)).collect();
        let mut out = HashMap::new();
        for v in self.volumes()? {
            if let Some(m) = mounted.get(&v.key) {
                // Keep reads cheap: only write when the mount moved or the info is stale.
                if m.mount_point.to_string_lossy() != v.mount_point || now_secs() - v.last_seen > 60 {
                    self.conn.execute(
                        "UPDATE volumes SET mount_point=?2, free_bytes=?3, total_bytes=?4, last_seen=?5 WHERE id=?1",
                        params![
                            v.id,
                            m.mount_point.to_string_lossy(),
                            m.free_bytes as i64,
                            m.total_bytes as i64,
                            now_secs()
                        ],
                    )?;
                }
                out.insert(v.id, m.mount_point.clone());
            } else if v.key.starts_with("path:") && Path::new(&v.mount_point).is_dir() {
                out.insert(v.id, PathBuf::from(&v.mount_point));
            }
        }
        Ok(out)
    }

    pub fn forget_volume(&mut self, id: i64, min_dupe_size: u64) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute(
            "DELETE FROM names_fts WHERE rowid IN (SELECT id FROM files WHERE volume_id=?1)",
            [id],
        )?;
        tx.execute(
            "DELETE FROM names_fts WHERE rowid IN (SELECT -id FROM dirs WHERE volume_id=?1)",
            [id],
        )?;
        tx.execute("DELETE FROM files WHERE volume_id=?1", [id])?;
        tx.execute("DELETE FROM dirs WHERE volume_id=?1", [id])?;
        tx.execute("DELETE FROM volumes WHERE id=?1", [id])?;
        tx.execute("DELETE FROM roots WHERE volume_id=?1", [id])?;
        tx.execute("DELETE FROM history WHERE volume_id=?1", [id])?;
        tx.commit()?;
        self.refresh_groups(min_dupe_size)?;
        Ok(())
    }

    /// Bring everything indexed under `root_rel` on `vol_id` in line with `tree`.
    /// Diff-based: unchanged folders and files are not written at all, and files
    /// whose size, mtime and inode did not change keep their cached hashes.
    pub fn write_tree(
        &mut self,
        vol_id: i64,
        vol_label: &str,
        root_rel: &str,
        tree: &DirNode,
    ) -> Result<WriteStats> {
        let timing = std::env::var_os("ATLAS_TIMING").is_some();
        let t = std::time::Instant::now();
        let lap = |what: &str| {
            if timing {
                eprintln!("\n[write] {what}: {:?}", t.elapsed());
            }
        };
        let mut ws = WriteStats::default();
        let tx = self.conn.transaction()?;
        let prefix = subtree_prefix(root_rel);

        // 1. What is indexed there now.
        struct OldDir {
            id: i64,
            mtime: i64,
            total: i64,
            fc: i64,
            dc: i64,
            sig: Option<Vec<u8>>,
            is_pkg: bool,
            pkg: Option<i64>,
            seen: bool,
        }
        struct OldFile {
            id: i64,
            size: i64,
            mtime: i64,
            inode: i64,
            pkg: Option<i64>,
        }
        let mut old_dirs: HashMap<String, OldDir> = HashMap::new();
        {
            let mut st = tx.prepare(
                "SELECT id, path, mtime, total_size, file_count, dir_count, struct_sig, is_pkg, pkg_id FROM dirs
                 WHERE volume_id=?1 AND (?2='' OR path=?2 OR substr(path,1,length(?3))=?3)",
            )?;
            let mut rows = st.query(params![vol_id, root_rel, prefix])?;
            while let Some(r) = rows.next()? {
                old_dirs.insert(
                    r.get(1)?,
                    OldDir {
                        id: r.get(0)?,
                        mtime: r.get(2)?,
                        total: r.get(3)?,
                        fc: r.get(4)?,
                        dc: r.get(5)?,
                        sig: r.get(6)?,
                        is_pkg: r.get::<_, i64>(7)? != 0,
                        pkg: r.get(8)?,
                        seen: false,
                    },
                );
            }
        }
        let mut old_files: HashMap<i64, HashMap<String, OldFile>> = HashMap::new();
        if !old_dirs.is_empty() {
            let mut st = tx.prepare(
                "SELECT f.id, f.dir_id, f.name, f.size, f.mtime, f.inode, f.pkg_id FROM files f JOIN dirs d ON d.id=f.dir_id
                 WHERE d.volume_id=?1 AND (?2='' OR d.path=?2 OR substr(d.path,1,length(?3))=?3)",
            )?;
            let mut rows = st.query(params![vol_id, root_rel, prefix])?;
            while let Some(r) = rows.next()? {
                old_files.entry(r.get(1)?).or_default().insert(
                    r.get(2)?,
                    OldFile { id: r.get(0)?, size: r.get(3)?, mtime: r.get(4)?, inode: r.get(5)?, pkg: r.get(6)? },
                );
            }
        }
        lap("load");

        // 2. Ancestors of the root (created as placeholders when missing).
        let mut next_dir: i64 =
            tx.query_row("SELECT COALESCE(MAX(id),0)+1 FROM dirs", [], |r| r.get(0))?;
        let mut next_file: i64 =
            tx.query_row("SELECT COALESCE(MAX(id),0)+1 FROM files", [], |r| r.get(0))?;
        let mut ancestors: Vec<i64> = Vec::new();
        let mut parent: Option<i64> = None;
        let parts: Vec<&str> = root_rel.split('/').filter(|s| !s.is_empty()).collect();
        for depth in 0..parts.len() {
            let path = parts[..depth].join("/");
            let name = if depth == 0 { vol_label.to_string() } else { parts[depth - 1].to_string() };
            let existing: Option<i64> = tx
                .query_row(
                    "SELECT id FROM dirs WHERE volume_id=?1 AND path=?2",
                    params![vol_id, path],
                    |r| r.get(0),
                )
                .optional()?;
            let id = match existing {
                Some(id) => id,
                None => {
                    let id = next_dir;
                    next_dir += 1;
                    tx.execute(
                        "INSERT INTO dirs(id,volume_id,parent_id,path,name,depth) VALUES(?1,?2,?3,?4,?5,?6)",
                        params![id, vol_id, parent, path, name, depth as i64],
                    )?;
                    tx.execute("INSERT INTO names_fts(rowid,name) VALUES(?1,?2)", params![-id, name])?;
                    id
                }
            };
            ancestors.push(id);
            parent = Some(id);
        }

        // 3. Apply the differences.
        {
            let mut ins_dir = tx.prepare(
                "INSERT INTO dirs(id,volume_id,parent_id,path,name,depth,mtime,total_size,file_count,dir_count,struct_sig,is_pkg,pkg_id,ext)
                 VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14)",
            )?;
            let mut up_dir = tx.prepare(
                "UPDATE dirs SET mtime=?2, total_size=?3, file_count=?4, dir_count=?5, struct_sig=?6, content_hash=NULL WHERE id=?1",
            )?;
            let mut pkg_dir = tx.prepare("UPDATE dirs SET is_pkg=?2, pkg_id=?3, ext=?4 WHERE id=?1")?;
            let mut pkg_file = tx.prepare("UPDATE files SET pkg_id=?2 WHERE id=?1")?;
            let mut ins_file = tx.prepare(
                "INSERT INTO files(id,volume_id,dir_id,name,ext,size,mtime,inode,pkg_id) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",
            )?;
            let mut up_file = tx.prepare(
                "UPDATE files SET size=?2, mtime=?3, inode=?4, partial_hash=NULL, full_hash=NULL, is_link=0 WHERE id=?1",
            )?;
            let mut del_file = tx.prepare("DELETE FROM files WHERE id=?1")?;
            let mut ins_fts = tx.prepare("INSERT INTO names_fts(rowid,name) VALUES(?1,?2)")?;
            let mut del_fts = tx.prepare("DELETE FROM names_fts WHERE rowid=?1")?;
            let root_name = if root_rel.is_empty() { vol_label.to_string() } else { tree.name.clone() };

            // Package containing the scan root, if the root lies inside one.
            let root_pkg: Option<i64> = match parent {
                Some(p) => tx
                    .query_row("SELECT is_pkg, pkg_id FROM dirs WHERE id=?1", [p], |r| {
                        Ok((r.get::<_, i64>(0)?, r.get::<_, Option<i64>>(1)?))
                    })
                    .optional()?
                    .and_then(|(is, pk)| pk.or(if is != 0 { Some(p) } else { None })),
                None => None,
            };

            // Parents of folders kept as-is: their totals are recomputed from the index.
            let mut kept_parents: Vec<i64> = Vec::new();
            // Existing folders whose files changed: their folder hashes are stale.
            let mut dirty: std::collections::HashSet<i64> = std::collections::HashSet::new();
            // (node, parent id, rel path, depth, name, containing package)
            type Frame<'a> = (&'a DirNode, Option<i64>, String, usize, String, Option<i64>);
            let mut stack: Vec<Frame> =
                vec![(tree, parent, root_rel.to_string(), parts.len(), root_name, root_pkg)];
            while let Some((node, parent_id, path, depth, name, pkg)) = stack.pop() {
                let existed = old_dirs.contains_key(&path);
                let is_pkg = node.is_pkg && pkg.is_none();
                let pkg_ext = if is_pkg { ext_of(&name) } else { String::new() };
                let id = match old_dirs.get_mut(&path) {
                    Some(od) => {
                        od.seen = true;
                        if !node.unreadable && (od.mtime != node.mtime
                            || od.total != node.total_size as i64
                            || od.fc != node.file_count as i64
                            || od.dc != node.dir_count as i64
                            || od.sig.as_deref() != Some(&node.sig[..]))
                        {
                            up_dir.execute(params![
                                od.id,
                                node.mtime,
                                node.total_size as i64,
                                node.file_count as i64,
                                node.dir_count as i64,
                                &node.sig[..]
                            ])?;
                            ws.dirs_changed += 1;
                        }
                        if od.is_pkg != is_pkg || od.pkg != pkg {
                            pkg_dir.execute(params![od.id, is_pkg, pkg, pkg_ext])?;
                        }
                        od.id
                    }
                    None => {
                        let id = next_dir;
                        next_dir += 1;
                        ins_dir.execute(params![
                            id,
                            vol_id,
                            parent_id,
                            path,
                            name,
                            depth as i64,
                            node.mtime,
                            node.total_size as i64,
                            node.file_count as i64,
                            node.dir_count as i64,
                            &node.sig[..],
                            is_pkg,
                            pkg,
                            pkg_ext
                        ])?;
                        ins_fts.execute(params![-id, name])?;
                        ws.dirs_added += 1;
                        id
                    }
                };
                if node.unreadable && existed {
                    // Couldn't list it this time: keep everything the index knew below it.
                    let sub = subtree_prefix(&path);
                    let keep: Vec<i64> = old_dirs
                        .iter_mut()
                        .filter(|(p, _)| *p == &path || p.starts_with(&sub))
                        .map(|(_, d)| {
                            d.seen = true;
                            d.id
                        })
                        .collect();
                    for k in keep {
                        old_files.remove(&k);
                    }
                    if let Some(p) = parent_id {
                        kept_parents.push(p);
                    }
                    ws.dirs_kept += 1;
                    continue;
                }
                let mut olds = old_files.remove(&id).unwrap_or_default();
                let before = ws.files_added + ws.files_changed + ws.files_removed;
                for f in &node.files {
                    match olds.remove(&f.name) {
                        Some(o) => {
                            if o.size != f.size as i64 || o.mtime != f.mtime || o.inode != f.inode as i64 {
                                up_file.execute(params![o.id, f.size as i64, f.mtime, f.inode as i64])?;
                                ws.files_changed += 1;
                            }
                            if o.pkg != pkg {
                                pkg_file.execute(params![o.id, pkg])?;
                            }
                        }
                        None => {
                            let fid = next_file;
                            next_file += 1;
                            ins_file.execute(params![
                                fid,
                                vol_id,
                                id,
                                f.name,
                                ext_of(&f.name),
                                f.size as i64,
                                f.mtime,
                                f.inode as i64,
                                pkg
                            ])?;
                            ins_fts.execute(params![fid, f.name])?;
                            ws.files_added += 1;
                        }
                    }
                }
                for (_, o) in olds {
                    del_file.execute([o.id])?;
                    del_fts.execute([o.id])?;
                    ws.files_removed += 1;
                }
                if existed && ws.files_added + ws.files_changed + ws.files_removed > before {
                    dirty.insert(id);
                }
                let child_pkg = if is_pkg { Some(id) } else { pkg };
                for d in node.dirs.iter().rev() {
                    stack.push((d, Some(id), join_rel(&path, &d.name), depth + 1, d.name.clone(), child_pkg));
                }
            }

            let mut clear = tx.prepare(
                "WITH RECURSIVE a(id) AS (SELECT ?1 UNION SELECT d.parent_id FROM dirs d JOIN a ON d.id=a.id
                   WHERE d.parent_id IS NOT NULL)
                 UPDATE dirs SET content_hash=NULL WHERE id IN a AND content_hash IS NOT NULL",
            )?;
            for id in &dirty {
                clear.execute([id])?;
            }

            for p in &kept_parents {
                for id in ancestors_inclusive(&tx, *p)? {
                    recompute_dir(&tx, id)?;
                }
            }

            // Folders that disappeared, and their files.
            let mut del_dir = tx.prepare("DELETE FROM dirs WHERE id=?1")?;
            for od in old_dirs.values().filter(|d| !d.seen) {
                for (_, o) in old_files.remove(&od.id).unwrap_or_default() {
                    del_file.execute([o.id])?;
                    del_fts.execute([o.id])?;
                    ws.files_removed += 1;
                }
                del_dir.execute([od.id])?;
                del_fts.execute([-od.id])?;
                ws.dirs_removed += 1;
            }
        }
        lap("diff");

        // 4. Roll sizes and signatures up the ancestor chain.
        for id in ancestors.iter().rev() {
            recompute_dir(&tx, *id)?;
        }
        tx.execute("UPDATE volumes SET last_scan=?2 WHERE id=?1", params![vol_id, now_secs()])?;
        tx.commit()?;
        lap("commit");
        Ok(ws)
    }

    /// Rebuild the materialised duplicate groups from file/folder hashes.
    pub fn refresh_groups(&self, min_size: u64) -> Result<()> {
        self.conn.execute_batch("BEGIN; DELETE FROM dupe_groups;")?;
        let r = (|| -> Result<()> {
            self.conn.execute(
                "INSERT INTO dupe_groups(kind,hash,size,n,covered,wasted,name,ext,file_count)
                 SELECT 'file', f.full_hash, f.size, COUNT(*), SUM(d.in_dup), 0, MIN(f.name), MIN(f.ext), 1
                 FROM files f JOIN dirs d ON d.id=f.dir_id
                 WHERE f.full_hash IS NOT NULL AND f.size>=?1 AND f.size>0 AND f.is_link=0 AND f.pkg_id IS NULL
                 GROUP BY f.full_hash HAVING COUNT(*)>1 AND SUM(d.in_dup)<COUNT(*)",
                [min_size.max(1) as i64],
            )?;
            self.conn.execute(
                "INSERT INTO dupe_groups(kind,hash,size,n,covered,wasted,name,ext,file_count)
                 SELECT 'dir', d.content_hash, MAX(d.total_size), COUNT(*), SUM(COALESCE(p.in_dup,0)), 0,
                        MIN(d.name), MAX(d.ext), MAX(d.file_count)
                 FROM dirs d LEFT JOIN dirs p ON p.id=d.parent_id
                 WHERE d.content_hash IS NOT NULL AND d.total_size>0 AND d.pkg_id IS NULL
                 GROUP BY d.content_hash HAVING COUNT(*)>1 AND SUM(COALESCE(p.in_dup,0))<COUNT(*)",
                [],
            )?;
            // Copies inside an already-duplicated folder are reported with that folder;
            // only the uncovered copies count, and one copy must always be kept.
            self.conn.execute(
                "UPDATE dupe_groups SET wasted = size * ((n-covered) - CASE WHEN covered>0 THEN 0 ELSE 1 END)",
                [],
            )?;
            self.conn.execute("DELETE FROM dupe_groups WHERE wasted<=0", [])?;
            Ok(())
        })();
        match r {
            Ok(()) => {
                self.conn.execute_batch("COMMIT")?;
                Ok(())
            }
            Err(e) => {
                let _ = self.conn.execute_batch("ROLLBACK");
                Err(e)
            }
        }
    }

    /// Snapshot a drive's totals after a scan (at most one point per hour is kept).
    pub fn record_history(&self, vol: i64, used_bytes: u64) -> Result<()> {
        let (bytes, files): (i64, i64) = self.conn.query_row(
            "SELECT COALESCE(SUM(total_size),0), COALESCE(SUM(file_count),0) FROM dirs WHERE volume_id=?1 AND parent_id IS NULL",
            [vol],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let now = now_secs();
        self.conn.execute("DELETE FROM history WHERE volume_id=?1 AND ts > ?2", params![vol, now - 3600])?;
        self.conn.execute(
            "INSERT INTO history(volume_id,ts,indexed_bytes,files,used_bytes) VALUES(?1,?2,?3,?4,?5)",
            params![vol, now, bytes, files, used_bytes as i64],
        )?;
        Ok(())
    }

    pub fn history(&self, vol: Option<i64>) -> Result<Vec<HistoryPoint>> {
        let mut st = self.conn.prepare(
            "SELECT volume_id, ts, indexed_bytes, files, used_bytes FROM history
             WHERE ?1 IS NULL OR volume_id=?1 ORDER BY volume_id, ts",
        )?;
        let v = st
            .query_map([vol], |r| {
                Ok(HistoryPoint {
                    volume_id: r.get(0)?,
                    ts: r.get(1)?,
                    indexed_bytes: r.get(2)?,
                    files: r.get(3)?,
                    used_bytes: r.get(4)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(v)
    }

    /// Remember that `rel` was indexed on `vol` (folding nested roots together).
    pub fn add_root(&self, vol: i64, rel: &str) -> Result<()> {
        let covered: bool = self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM roots WHERE volume_id=?1 AND (path='' OR path=?2 OR substr(?2,1,length(path)+1)=path||'/'))",
            params![vol, rel],
            |r| r.get(0),
        )?;
        if covered {
            return Ok(());
        }
        self.conn.execute(
            "DELETE FROM roots WHERE volume_id=?1 AND (?2='' OR substr(path,1,length(?2)+1)=?2||'/')",
            params![vol, rel],
        )?;
        self.conn.execute("INSERT INTO roots(volume_id,path) VALUES(?1,?2)", params![vol, rel])?;
        Ok(())
    }

    /// Folders that were indexed on a volume (what "rescan" should walk again).
    pub fn roots(&self, vol: i64) -> Result<Vec<String>> {
        let mut v: Vec<String> = self
            .conn
            .prepare("SELECT path FROM roots WHERE volume_id=?1 ORDER BY path")?
            .query_map([vol], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        if v.is_empty() {
            // Indexes from before roots were recorded: real folders under placeholders.
            v = self
                .conn
                .prepare(
                    "SELECT d.path FROM dirs d LEFT JOIN dirs p ON p.id=d.parent_id
                     WHERE d.volume_id=?1 AND d.mtime<>0 AND (p.id IS NULL OR p.mtime=0) ORDER BY d.path",
                )?
                .query_map([vol], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?;
        }
        Ok(v)
    }

    /// Absolute paths to rescan for connected volumes (all connected when `ids` is None).
    pub fn rescan_paths(&self, ids: Option<&[i64]>) -> Result<Vec<PathBuf>> {
        let mounts = self.online_mounts()?;
        let mut out = Vec::new();
        for (vol, mount) in mounts {
            if ids.is_none_or(|ids| ids.contains(&vol)) {
                for r in self.roots(vol)? {
                    out.push(crate::util::abs_path(&mount, &r));
                }
            }
        }
        out.sort();
        Ok(out)
    }

    pub fn get_meta(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row("SELECT value FROM meta WHERE key=?1", [key], |r| r.get(0))
            .optional()?)
    }

    pub fn set_meta(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO meta(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    /// Remove a single file row (after it was trashed) and fix up its folders.
    pub fn remove_file(&mut self, file_id: i64) -> Result<()> {
        let tx = self.conn.transaction()?;
        let dir: Option<i64> = tx
            .query_row("SELECT dir_id FROM files WHERE id=?1", [file_id], |r| r.get(0))
            .optional()?;
        tx.execute("DELETE FROM names_fts WHERE rowid=?1", [file_id])?;
        tx.execute("DELETE FROM files WHERE id=?1", [file_id])?;
        if let Some(d) = dir {
            for id in ancestors_inclusive(&tx, d)? {
                recompute_dir(&tx, id)?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Remove a folder and everything below it (after it was trashed).
    pub fn remove_dir(&mut self, dir_id: i64) -> Result<()> {
        let tx = self.conn.transaction()?;
        let row: Option<(i64, String, Option<i64>)> = tx
            .query_row("SELECT volume_id, path, parent_id FROM dirs WHERE id=?1", [dir_id], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })
            .optional()?;
        if let Some((vol, path, parent)) = row {
            delete_subtree(&tx, vol, &path)?;
            if let Some(p) = parent {
                for id in ancestors_inclusive(&tx, p)? {
                    recompute_dir(&tx, id)?;
                }
            }
        }
        tx.commit()?;
        Ok(())
    }
}

/// Columns added after the first release.
fn migrate(conn: &Connection) -> Result<()> {
    let has = |table: &str, col: &str| -> Result<bool> {
        let n: i64 = conn.query_row(
            &format!("SELECT COUNT(*) FROM pragma_table_info('{table}') WHERE name=?1"),
            [col],
            |r| r.get(0),
        )?;
        Ok(n > 0)
    };
    for (t, c, decl) in [
        ("dirs", "is_pkg", "INTEGER NOT NULL DEFAULT 0"),
        ("dirs", "pkg_id", "INTEGER"),
        ("dirs", "ext", "TEXT NOT NULL DEFAULT ''"),
        ("files", "pkg_id", "INTEGER"),
    ] {
        if !has(t, c)? {
            conn.execute_batch(&format!("ALTER TABLE {t} ADD COLUMN {c} {decl}"))?;
        }
    }
    Ok(())
}

/// `dir` and all its ancestors, deepest first.
fn ancestors_inclusive(tx: &Transaction, dir: i64) -> Result<Vec<i64>> {
    let mut out = vec![dir];
    let mut cur = dir;
    while let Some(p) = tx
        .query_row("SELECT parent_id FROM dirs WHERE id=?1", [cur], |r| r.get::<_, Option<i64>>(0))
        .optional()?
        .flatten()
    {
        out.push(p);
        cur = p;
    }
    Ok(out)
}

fn delete_subtree(tx: &Transaction, vol_id: i64, rel: &str) -> Result<()> {
    let prefix = subtree_prefix(rel);
    tx.execute_batch(
        "CREATE TEMP TABLE IF NOT EXISTS del_dirs(id INTEGER PRIMARY KEY); DELETE FROM del_dirs;",
    )?;
    tx.execute(
        "INSERT INTO del_dirs SELECT id FROM dirs
         WHERE volume_id=?1 AND (?2='' OR path=?2 OR substr(path,1,length(?3))=?3)",
        params![vol_id, rel, prefix],
    )?;
    tx.execute_batch(
        "DELETE FROM names_fts WHERE rowid IN (SELECT id FROM files WHERE dir_id IN (SELECT id FROM del_dirs));
         DELETE FROM names_fts WHERE rowid IN (SELECT -id FROM del_dirs);
         DELETE FROM files WHERE dir_id IN (SELECT id FROM del_dirs);
         DELETE FROM dirs WHERE id IN (SELECT id FROM del_dirs);",
    )?;
    Ok(())
}

/// Recompute a folder's totals and structure signature from its direct children.
fn recompute_dir(tx: &Transaction, id: i64) -> Result<()> {
    let files: Vec<(String, u64)> = tx
        .prepare_cached("SELECT name, size FROM files WHERE dir_id=?1 ORDER BY name")?
        .query_map([id], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? as u64)))?
        .collect::<rusqlite::Result<_>>()?;
    let dirs: Vec<(String, Vec<u8>, i64, i64, i64)> = tx
        .prepare_cached(
            "SELECT name, COALESCE(struct_sig, x''), total_size, file_count, dir_count
             FROM dirs WHERE parent_id=?1 ORDER BY name",
        )?
        .query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let sig = struct_sig(
        files.iter().map(|(n, s)| (n.as_str(), *s)),
        dirs.iter().map(|(n, s, ..)| (n.as_str(), s.as_slice())),
    );
    let total: i64 = files.iter().map(|f| f.1 as i64).sum::<i64>() + dirs.iter().map(|d| d.2).sum::<i64>();
    let fc: i64 = files.len() as i64 + dirs.iter().map(|d| d.3).sum::<i64>();
    let dc: i64 = dirs.len() as i64 + dirs.iter().map(|d| d.4).sum::<i64>();
    tx.execute(
        "UPDATE dirs SET total_size=?2, file_count=?3, dir_count=?4, struct_sig=?5,
           content_hash = CASE WHEN struct_sig IS ?5 THEN content_hash ELSE NULL END WHERE id=?1",
        params![id, total, fc, dc, &sig[..]],
    )?;
    Ok(())
}
