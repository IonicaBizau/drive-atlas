//! Space statistics and duplicate group listings, computed from the index
//! (so they also cover drives that are not connected).

use crate::index::{Db, VolumeRow};
use crate::search::{dir_item, file_item, Ctx, Item, DIR_COLS, FILE_COLS};
use crate::util::{category_of, category_sql, now_secs, CATEGORIES};
use crate::volumes::display_root;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Serialize, Debug)]
pub struct VolumeStat {
    #[serde(flatten)]
    pub row: VolumeRow,
    pub online: bool,
    pub display_root: String,
    pub indexed_bytes: i64,
    pub indexed_files: i64,
    pub indexed_dirs: i64,
    /// Bytes on this drive that belong to duplicate sets (any copy).
    pub dupe_bytes: i64,
}

#[derive(Serialize, Debug, Clone)]
pub struct CategoryStat {
    pub name: String,
    pub files: i64,
    pub bytes: i64,
    pub wasted: i64,
}

#[derive(Serialize, Debug)]
pub struct Group {
    pub kind: String,
    pub hash: String,
    pub name: String,
    pub size: i64,
    pub copies: i64,
    pub wasted: i64,
    pub file_count: i64,
    pub entries: Vec<Item>,
}

#[derive(Serialize, Debug)]
pub struct Overview {
    pub volumes: Vec<VolumeStat>,
    pub total_files: i64,
    pub total_bytes: i64,
    pub total_dirs: i64,
    pub wasted_bytes: i64,
    pub wasted_file_bytes: i64,
    pub wasted_dir_bytes: i64,
    /// Redundant copies that sit on connected drives (can be trashed now).
    pub reclaim_now_bytes: i64,
    /// Waste from extra copies on the *same* drive (not backups on other drives).
    pub same_drive_bytes: i64,
    pub file_groups: i64,
    pub dir_groups: i64,
    pub categories: Vec<CategoryStat>,
    pub top_groups: Vec<Group>,
    pub junk: Vec<JunkStat>,
}

#[derive(Serialize, Debug)]
pub struct JunkStat {
    pub key: String,
    pub title: String,
    pub files: i64,
    pub bytes: i64,
}

#[derive(Serialize, Debug)]
pub struct Summary {
    pub volumes: Vec<VolumeStat>,
    pub total_files: i64,
    pub total_bytes: i64,
    pub wasted_bytes: i64,
    pub wasted_file_bytes: i64,
    pub wasted_dir_bytes: i64,
    pub file_groups: i64,
    pub dir_groups: i64,
}

/// Cheap: drives with indexed totals and duplicate totals (no per-file scans).
pub fn summary(db: &Db) -> Result<Summary> {
    let ctx = Ctx::new(db)?;
    let mut idx: HashMap<i64, (i64, i64, i64)> = HashMap::new();
    {
        let mut st = db.conn.prepare(
            "SELECT volume_id, SUM(total_size), SUM(file_count), SUM(dir_count)+COUNT(*) FROM dirs
             WHERE parent_id IS NULL GROUP BY volume_id",
        )?;
        let mut rows = st.query([])?;
        while let Some(r) = rows.next()? {
            idx.insert(r.get(0)?, (r.get(1)?, r.get(2)?, r.get(3)?));
        }
    }
    let volumes: Vec<VolumeStat> = db
        .volumes()?
        .into_iter()
        .map(|row| {
            let (b, f, d) = idx.get(&row.id).copied().unwrap_or_default();
            VolumeStat {
                online: ctx.mounts.contains_key(&row.id),
                display_root: display_root(std::path::Path::new(&row.mount_point)).to_string_lossy().into_owned(),
                indexed_bytes: b,
                indexed_files: f,
                indexed_dirs: d,
                dupe_bytes: 0,
                row,
            }
        })
        .collect();
    let (wf, wd, fg, dg): (i64, i64, i64, i64) = db.conn.query_row(
        "SELECT COALESCE(SUM(CASE WHEN kind='file' THEN wasted END),0), COALESCE(SUM(CASE WHEN kind='dir' THEN wasted END),0),
                COALESCE(SUM(kind='file'),0), COALESCE(SUM(kind='dir'),0) FROM dupe_groups",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )?;
    Ok(Summary {
        total_files: volumes.iter().map(|v| v.indexed_files).sum(),
        total_bytes: volumes.iter().map(|v| v.indexed_bytes).sum(),
        volumes,
        wasted_bytes: wf + wd,
        wasted_file_bytes: wf,
        wasted_dir_bytes: wd,
        file_groups: fg,
        dir_groups: dg,
    })
}

pub fn overview(db: &Db) -> Result<Overview> {
    let ctx = Ctx::new(db)?;
    let sum = summary(db)?;

    // Walk all duplicate entries once: reclaimable-now, same-drive waste, per-volume bytes.
    let mut reclaim_now = 0i64;
    let mut same_drive = 0i64;
    let mut vol_waste: HashMap<i64, i64> = HashMap::new();
    for kind in ["file", "dir"] {
        let sql = if kind == "file" {
            "SELECT g.hash, g.size, g.wasted, f.volume_id, d.in_dup FROM dupe_groups g
             JOIN files f ON f.full_hash=g.hash AND f.is_link=0 AND f.pkg_id IS NULL JOIN dirs d ON d.id=f.dir_id
             WHERE g.kind='file' ORDER BY g.hash"
        } else {
            "SELECT g.hash, g.size, g.wasted, d.volume_id, COALESCE(p.in_dup,0) FROM dupe_groups g
             JOIN dirs d ON d.content_hash=g.hash AND d.pkg_id IS NULL LEFT JOIN dirs p ON p.id=d.parent_id
             WHERE g.kind='dir' ORDER BY g.hash"
        };
        let mut st = db.conn.prepare(sql)?;
        let mut rows = st.query([])?;
        struct G {
            hash: Vec<u8>,
            size: i64,
            wasted: i64,
            online_uncovered: i64,
            per_vol: HashMap<i64, i64>,
        }
        let flush = |g: &Option<G>, now: &mut i64, same: &mut i64| {
            if let Some(g) = g {
                if g.size > 0 {
                    let units = g.wasted / g.size;
                    *now += g.size * units.min(g.online_uncovered);
                    let same_units: i64 = g.per_vol.values().map(|c| (c - 1).max(0)).sum();
                    *same += g.size * units.min(same_units);
                }
            }
        };
        let mut cur: Option<G> = None;
        while let Some(r) = rows.next()? {
            let hash: Vec<u8> = r.get(0)?;
            let vol: i64 = r.get(3)?;
            let covered: i64 = r.get(4)?;
            if cur.as_ref().map(|c| &c.hash) != Some(&hash) {
                flush(&cur, &mut reclaim_now, &mut same_drive);
                cur = Some(G { hash, size: r.get(1)?, wasted: r.get(2)?, online_uncovered: 0, per_vol: HashMap::new() });
            }
            let g = cur.as_mut().unwrap();
            if covered == 0 {
                if ctx.mounts.contains_key(&vol) {
                    g.online_uncovered += 1;
                }
                *g.per_vol.entry(vol).or_default() += 1;
                *vol_waste.entry(vol).or_default() += g.size;
            }
        }
        flush(&cur, &mut reclaim_now, &mut same_drive);
    }

    let mut volumes = sum.volumes;
    for v in &mut volumes {
        v.dupe_bytes = vol_waste.get(&v.row.id).copied().unwrap_or(0);
    }

    let categories = categories(db, None)?;
    let top_groups = groups(
        db,
        &GroupQuery { kind: None, limit: 6, ..Default::default() },
    )?;
    let junk = junk(db)?;

    Ok(Overview {
        total_files: sum.total_files,
        total_bytes: sum.total_bytes,
        total_dirs: volumes.iter().map(|v| v.indexed_dirs).sum(),
        volumes,
        wasted_bytes: sum.wasted_bytes,
        wasted_file_bytes: sum.wasted_file_bytes,
        wasted_dir_bytes: sum.wasted_dir_bytes,
        reclaim_now_bytes: reclaim_now,
        same_drive_bytes: same_drive,
        file_groups: sum.file_groups,
        dir_groups: sum.dir_groups,
        categories,
        top_groups,
        junk,
    })
}

pub fn categories(db: &Db, volume_id: Option<i64>) -> Result<Vec<CategoryStat>> {
    let mut by: HashMap<&'static str, CategoryStat> = CATEGORIES
        .iter()
        .map(|c| (*c, CategoryStat { name: c.to_string(), files: 0, bytes: 0, wasted: 0 }))
        .collect();
    let (wh, args): (&str, Vec<i64>) = match volume_id {
        Some(v) => ("AND volume_id=?1", vec![v]),
        None => ("", vec![]),
    };
    // A package (Logic project, photo library…) counts as one item of its own type.
    let mut st = db.conn.prepare(&format!(
        "SELECT ext, COUNT(*), SUM(size) FROM files WHERE pkg_id IS NULL {wh} GROUP BY ext
         UNION ALL
         SELECT ext, COUNT(*), SUM(total_size) FROM dirs WHERE is_pkg=1 AND pkg_id IS NULL {wh} GROUP BY ext"
    ))?;
    let mut rows = st.query(rusqlite::params_from_iter(args.iter()))?;
    while let Some(r) = rows.next()? {
        let ext: String = r.get(0)?;
        let c = by.get_mut(category_of(&ext)).unwrap();
        c.files += r.get::<_, i64>(1)?;
        c.bytes += r.get::<_, Option<i64>>(2)?.unwrap_or(0);
    }
    let mut st = db
        .conn
        .prepare("SELECT ext, SUM(wasted) FROM dupe_groups WHERE kind='file' OR ext<>'' GROUP BY ext")?;
    let mut rows = st.query([])?;
    while let Some(r) = rows.next()? {
        let ext: String = r.get(0)?;
        by.get_mut(category_of(&ext)).unwrap().wasted += r.get::<_, i64>(1)?;
    }
    let mut v: Vec<CategoryStat> = by.into_values().filter(|c| c.files > 0).collect();
    v.sort_by_key(|c| std::cmp::Reverse(c.bytes));
    Ok(v)
}

const INSTALLER_EXTS: &str = "'dmg','iso','pkg','exe','msi','appimage','deb','rpm','ipsw','xip'";

fn junk(db: &Db) -> Result<Vec<JunkStat>> {
    let old = now_secs() - 2 * 365 * 86400;
    let q = |sql: &str| -> Result<(i64, i64)> {
        Ok(db.conn.query_row(sql, [], |r| Ok((r.get(0)?, r.get::<_, Option<i64>>(1)?.unwrap_or(0))))?)
    };
    let mut out = Vec::new();
    let (f, b) = q(&format!("SELECT COUNT(*), SUM(size) FROM files WHERE ext IN ({INSTALLER_EXTS})"))?;
    out.push(JunkStat { key: "installers".into(), title: "Installers & disk images".into(), files: f, bytes: b });
    let (f, b) = q(&format!("SELECT COUNT(*), SUM(size) FROM files WHERE size >= 104857600 AND mtime < {old}"))?;
    out.push(JunkStat { key: "old_large".into(), title: "Large files untouched for 2+ years".into(), files: f, bytes: b });
    let (f, b) = q(&format!(
        "SELECT COUNT(*), SUM(size) FROM files WHERE {}",
        category_sql("Archives", "ext")
    ))?;
    out.push(JunkStat { key: "archives".into(), title: "Archives (zip, rar, 7z…)".into(), files: f, bytes: b });
    Ok(out)
}

#[derive(Deserialize, Debug, Clone)]
#[serde(default)]
pub struct FileListQuery {
    /// largest | old_large | installers | archives | largest_dirs
    pub kind: String,
    pub volume_id: Option<i64>,
    pub category: Option<String>,
    pub limit: i64,
    pub offset: i64,
}

impl Default for FileListQuery {
    fn default() -> Self {
        FileListQuery { kind: "largest".into(), volume_id: None, category: None, limit: 100, offset: 0 }
    }
}

pub fn file_list(db: &Db, q: &FileListQuery) -> Result<Vec<Item>> {
    let ctx = Ctx::new(db)?;
    let vol = q.volume_id.map(|v| format!(" AND {{a}}.volume_id={v}")).unwrap_or_default();
    if q.kind == "largest_dirs" {
        // Folders that are big on their own, not just because one child is big.
        let sql = format!(
            "SELECT {DIR_COLS} FROM dirs d WHERE d.depth>0 AND d.total_size>0 AND d.is_pkg=0 AND d.pkg_id IS NULL {}
             AND NOT EXISTS (SELECT 1 FROM dirs c WHERE c.parent_id=d.id AND c.total_size > d.total_size*0.8)
             ORDER BY d.total_size DESC LIMIT {} OFFSET {}",
            vol.replace("{a}", "d"),
            q.limit,
            q.offset
        );
        return Ok(db
            .conn
            .prepare(&sql)?
            .query_map([], |r| dir_item(&ctx, r))?
            .collect::<rusqlite::Result<Vec<_>>>()?);
    }
    let old = now_secs() - 2 * 365 * 86400;
    let mut cond = match q.kind.as_str() {
        "old_large" => format!("f.size >= 104857600 AND f.mtime < {old}"),
        "installers" => format!("f.ext IN ({INSTALLER_EXTS})"),
        "archives" => category_sql("Archives", "f.ext"),
        _ => "1".into(),
    };
    if let Some(c) = &q.category {
        cond = format!("{cond} AND {}", category_sql(c, "f.ext"));
    }
    let sql = format!(
        "SELECT {FILE_COLS} FROM files f JOIN dirs d ON d.id=f.dir_id WHERE {cond} AND f.pkg_id IS NULL {} ORDER BY f.size DESC LIMIT {} OFFSET {}",
        vol.replace("{a}", "f"),
        q.limit + q.offset,
        0
    );
    let mut items = db
        .conn
        .prepare(&sql)?
        .query_map([], |r| file_item(&ctx, r))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    // Packages behave like files in these lists.
    let pcond = match q.kind.as_str() {
        "old_large" => Some(format!("d.total_size >= 104857600 AND d.mtime < {old}")),
        "largest" => Some("1".to_string()),
        _ => None,
    };
    if let Some(mut pc) = pcond {
        if let Some(c) = &q.category {
            pc = format!("{pc} AND {}", category_sql(c, "d.ext"));
        }
        let sql = format!(
            "SELECT {DIR_COLS} FROM dirs d WHERE d.is_pkg=1 AND d.pkg_id IS NULL AND {pc} {} ORDER BY d.total_size DESC LIMIT {}",
            vol.replace("{a}", "d"),
            q.limit + q.offset
        );
        items.extend(db.conn.prepare(&sql)?.query_map([], |r| dir_item(&ctx, r))?.collect::<rusqlite::Result<Vec<_>>>()?);
        items.sort_by_key(|i| std::cmp::Reverse(i.size));
    }
    Ok(items.into_iter().skip(q.offset as usize).take(q.limit as usize).collect())
}

#[derive(Deserialize, Debug, Clone)]
#[serde(default)]
pub struct GroupQuery {
    /// "file", "dir" or None for both.
    pub kind: Option<String>,
    pub category: Option<String>,
    pub volume_id: Option<i64>,
    pub min_size: Option<i64>,
    pub q: Option<String>,
    /// "same": copies on one drive (real waste) · "across": copies on different drives (backups).
    pub scope: Option<String>,
    pub sort: String,
    pub limit: i64,
    pub offset: i64,
}

impl Default for GroupQuery {
    fn default() -> Self {
        GroupQuery {
            kind: None,
            category: None,
            volume_id: None,
            min_size: None,
            q: None,
            scope: None,
            sort: "wasted".into(),
            limit: 50,
            offset: 0,
        }
    }
}

pub fn groups(db: &Db, q: &GroupQuery) -> Result<Vec<Group>> {
    let ctx = Ctx::new(db)?;
    let mut wh = vec!["1".to_string()];
    let mut args: Vec<rusqlite::types::Value> = Vec::new();
    if let Some(k) = &q.kind {
        wh.push(format!("g.kind='{}'", if k == "dir" { "dir" } else { "file" }));
    }
    if let Some(c) = &q.category {
        wh.push(format!("g.kind='file' AND {}", category_sql(c, "g.ext")));
    }
    if let Some(m) = q.min_size {
        wh.push(format!("g.size >= {m}"));
    }
    if let Some(s) = q.q.as_ref().filter(|s| !s.trim().is_empty()) {
        wh.push("g.name LIKE ?".into());
        args.push(format!("%{}%", s.trim()).into());
    }
    match q.scope.as_deref() {
        Some("same") => wh.push(
            "((g.kind='file' AND EXISTS(SELECT 1 FROM files f WHERE f.full_hash=g.hash AND f.is_link=0 AND f.pkg_id IS NULL
                 GROUP BY f.volume_id HAVING COUNT(*)>1))
              OR (g.kind='dir' AND EXISTS(SELECT 1 FROM dirs d WHERE d.content_hash=g.hash AND d.pkg_id IS NULL
                 GROUP BY d.volume_id HAVING COUNT(*)>1)))"
                .into(),
        ),
        Some("across") => wh.push(
            "((g.kind='file' AND (SELECT COUNT(DISTINCT f.volume_id) FROM files f WHERE f.full_hash=g.hash AND f.is_link=0 AND f.pkg_id IS NULL)>1)
              OR (g.kind='dir' AND (SELECT COUNT(DISTINCT d.volume_id) FROM dirs d WHERE d.content_hash=g.hash AND d.pkg_id IS NULL)>1))"
                .into(),
        ),
        _ => {}
    }
    if let Some(v) = q.volume_id {
        wh.push(format!(
            "((g.kind='file' AND EXISTS(SELECT 1 FROM files f WHERE f.full_hash=g.hash AND f.volume_id={v}))
              OR (g.kind='dir' AND EXISTS(SELECT 1 FROM dirs d WHERE d.content_hash=g.hash AND d.volume_id={v})))"
        ));
    }
    let order = match q.sort.as_str() {
        "size" => "g.size DESC",
        "copies" => "g.n DESC, g.wasted DESC",
        "name" => "g.name",
        _ => "g.wasted DESC",
    };
    let sql = format!(
        "SELECT g.kind, g.hash, g.name, g.size, g.n, g.wasted, g.file_count FROM dupe_groups g
         WHERE {} ORDER BY {order} LIMIT {} OFFSET {}",
        wh.join(" AND "),
        q.limit,
        q.offset
    );
    let mut st = db.conn.prepare(&sql)?;
    let heads = st
        .query_map(rusqlite::params_from_iter(args.iter()), |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, Vec<u8>>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, i64>(6)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;

    let mut fst = db.conn.prepare_cached(&format!(
        "SELECT {FILE_COLS} FROM files f JOIN dirs d ON d.id=f.dir_id WHERE f.full_hash=?1 AND f.is_link=0
         ORDER BY d.in_dup, f.volume_id, d.path"
    ))?;
    let mut dst = db.conn.prepare_cached(&format!(
        "SELECT {DIR_COLS} FROM dirs d WHERE d.content_hash=?1 ORDER BY d.volume_id, d.path"
    ))?;
    let mut out = Vec::new();
    for (kind, hash, name, size, n, wasted, fc) in heads {
        let entries = if kind == "file" {
            fst.query_map([&hash], |r| file_item(&ctx, r))?.collect::<rusqlite::Result<Vec<_>>>()?
        } else {
            dst.query_map([&hash], |r| dir_item(&ctx, r))?.collect::<rusqlite::Result<Vec<_>>>()?
        };
        out.push(Group {
            kind,
            hash: hex::encode(&hash),
            name,
            size,
            copies: n,
            wasted,
            file_count: fc,
            entries,
        });
    }
    Ok(out)
}

/// Children of a folder sized for a treemap (folders + one "files" bucket).
#[derive(Serialize, Debug)]
pub struct TreeNode {
    pub id: Option<i64>,
    pub name: String,
    pub size: i64,
    pub file_count: i64,
    pub is_dupe: bool,
    pub is_pkg: bool,
}

pub fn treemap(db: &Db, dir_id: i64) -> Result<Vec<TreeNode>> {
    let mut v: Vec<TreeNode> = db
        .conn
        .prepare(
            "SELECT id, name, total_size, file_count, in_dup, is_pkg FROM dirs WHERE parent_id=?1 AND total_size>0
             ORDER BY total_size DESC",
        )?
        .query_map([dir_id], |r| {
            Ok(TreeNode {
                id: Some(r.get(0)?),
                name: r.get(1)?,
                size: r.get(2)?,
                file_count: r.get(3)?,
                is_dupe: r.get::<_, i64>(4)? != 0,
                is_pkg: r.get::<_, i64>(5)? != 0,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    let (n, s): (i64, Option<i64>) =
        db.conn
            .query_row("SELECT COUNT(*), SUM(size) FROM files WHERE dir_id=?1", [dir_id], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?;
    if s.unwrap_or(0) > 0 {
        v.push(TreeNode { id: None, name: format!("{n} files"), size: s.unwrap(), file_count: n, is_dupe: false, is_pkg: false });
    }
    Ok(v)
}

#[derive(Serialize, Debug)]
pub struct SimilarPair {
    pub a: Item,
    pub b: Item,
    /// Files (directly inside each folder) that exist in both.
    pub shared_files: i64,
    pub shared_bytes: i64,
    pub a_only_files: i64,
    pub b_only_files: i64,
    /// shared bytes / bytes of the larger folder (direct files only).
    pub similarity: f64,
}

/// Folders whose direct files largely overlap without being exact copies —
/// typically an outdated backup next to the original.
pub fn similar_folders(db: &Db, min_similarity: f64, limit: usize) -> Result<Vec<SimilarPair>> {
    use std::collections::HashMap;
    // Files shared by ≥2 folders (hashes only exist for size-colliding files, which is
    // exactly the set that can be shared).
    let mut by_hash: HashMap<Vec<u8>, (i64, Vec<i64>)> = HashMap::new();
    {
        let mut st = db.conn.prepare(
            "SELECT full_hash, size, dir_id FROM files
             WHERE size>0 AND is_link=0 AND pkg_id IS NULL AND full_hash IN
               (SELECT full_hash FROM files WHERE full_hash IS NOT NULL AND size>0 AND is_link=0 AND pkg_id IS NULL
                GROUP BY full_hash HAVING COUNT(DISTINCT dir_id)>1)",
        )?;
        let mut rows = st.query([])?;
        while let Some(r) = rows.next()? {
            let e = by_hash.entry(r.get(0)?).or_insert((r.get(1)?, Vec::new()));
            let d: i64 = r.get(2)?;
            if !e.1.contains(&d) {
                e.1.push(d);
            }
        }
    }
    let mut pairs: HashMap<(i64, i64), (i64, i64)> = HashMap::new();
    for (size, dirs) in by_hash.values() {
        if dirs.len() > 40 {
            continue; // ubiquitous files (licenses, icons) say nothing about folders
        }
        for i in 0..dirs.len() {
            for j in i + 1..dirs.len() {
                let k = (dirs[i].min(dirs[j]), dirs[i].max(dirs[j]));
                let e = pairs.entry(k).or_default();
                e.0 += 1;
                e.1 += size;
            }
        }
    }
    let mut cand: Vec<((i64, i64), (i64, i64))> = pairs.into_iter().filter(|(_, (n, _))| *n >= 3).collect();
    cand.sort_by_key(|c| std::cmp::Reverse(c.1 .1));
    cand.truncate(limit * 8);

    let ctx = Ctx::new(db)?;
    let mut direct = db.conn.prepare_cached("SELECT COUNT(*), COALESCE(SUM(size),0) FROM files WHERE dir_id=?1 AND is_link=0")?;
    let mut dir_q = db.conn.prepare_cached(&format!("SELECT {DIR_COLS}, d.content_hash FROM dirs d WHERE d.id=?1"))?;
    let mut out = Vec::new();
    for ((a, b), (n, bytes)) in cand {
        let (na, sa): (i64, i64) = direct.query_row([a], |r| Ok((r.get(0)?, r.get(1)?)))?;
        let (nb, sb): (i64, i64) = direct.query_row([b], |r| Ok((r.get(0)?, r.get(1)?)))?;
        let sim = bytes as f64 / sa.max(sb).max(1) as f64;
        if sim < min_similarity {
            continue;
        }
        let (ia, ha) = dir_q.query_row([a], |r| Ok((dir_item(&ctx, r)?, r.get::<_, Option<Vec<u8>>>(11)?)))?;
        let (ib, hb) = dir_q.query_row([b], |r| Ok((dir_item(&ctx, r)?, r.get::<_, Option<Vec<u8>>>(11)?)))?;
        if ha.is_some() && ha == hb {
            continue; // exact duplicates are reported elsewhere
        }
        if (na == n && nb == n) || ia.covered && ib.covered {
            continue; // same direct files: difference is in sub-folders; or both inside duplicate folders
        }
        out.push(SimilarPair {
            a: ia,
            b: ib,
            shared_files: n,
            shared_bytes: bytes,
            a_only_files: (na - n).max(0),
            b_only_files: (nb - n).max(0),
            similarity: sim.min(1.0),
        });
        if out.len() >= limit {
            break;
        }
    }
    Ok(out)
}

#[derive(Serialize, Debug, Default)]
pub struct FolderDiff {
    /// Files only in A / only in B (by content, then by name).
    pub only_a: Vec<Item>,
    pub only_b: Vec<Item>,
    /// Same name on both sides but different content.
    pub changed: Vec<(Item, Item)>,
    pub same: i64,
}

/// What differs between two folders' direct files — to merge near-copies safely.
pub fn folder_diff(db: &Db, a: i64, b: i64) -> Result<FolderDiff> {
    let ctx = Ctx::new(db)?;
    let load = |dir: i64| -> Result<Vec<(Item, Option<Vec<u8>>)>> {
        Ok(db
            .conn
            .prepare_cached(&format!(
                "SELECT {FILE_COLS}, f.full_hash FROM files f JOIN dirs d ON d.id=f.dir_id WHERE f.dir_id=?1 ORDER BY f.name"
            ))?
            .query_map([dir], |r| Ok((file_item(&ctx, r)?, r.get::<_, Option<Vec<u8>>>(9)?)))?
            .collect::<rusqlite::Result<_>>()?)
    };
    let mut fa = load(a)?;
    let mut fb = load(b)?;
    let mut out = FolderDiff::default();

    // 1. Identical content (any name).
    let mut used_b = vec![false; fb.len()];
    let mut keep_a = Vec::new();
    for (ia, ha) in fa.drain(..) {
        let m = ha.as_ref().and_then(|h| {
            fb.iter().enumerate().position(|(j, (_, hb))| !used_b[j] && hb.as_ref() == Some(h))
        });
        match m {
            Some(j) => {
                used_b[j] = true;
                out.same += 1;
            }
            None => keep_a.push((ia, ha)),
        }
    }
    let rest_b: Vec<(Item, Option<Vec<u8>>)> =
        fb.drain(..).enumerate().filter(|(j, _)| !used_b[*j]).map(|(_, x)| x).collect();

    // 2. Same name: same size without hashes counts as the same, otherwise "changed".
    let mut by_name: HashMap<String, (Item, Option<Vec<u8>>)> =
        rest_b.into_iter().map(|x| (x.0.name.clone(), x)).collect();
    for (ia, ha) in keep_a {
        match by_name.remove(&ia.name) {
            Some((ib, hb)) => {
                if ia.size == ib.size && (ha.is_none() || hb.is_none()) {
                    out.same += 1;
                } else {
                    out.changed.push((ia, ib));
                }
            }
            None => out.only_a.push(ia),
        }
    }
    let mut only_b: Vec<Item> = by_name.into_values().map(|x| x.0).collect();
    only_b.sort_by(|x, y| x.name.cmp(&y.name));
    out.only_b = only_b;
    Ok(out)
}
