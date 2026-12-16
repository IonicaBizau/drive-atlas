//! Search and browse the index. Works for drives that are not connected.

use crate::index::{Db, VolumeRow};
use crate::util::{abs_path, category_sql, join_rel};
use crate::volumes::display_root;
use anyhow::Result;
use rusqlite::types::Value;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Serialize, Clone, Debug)]
pub struct Item {
    pub kind: &'static str,
    pub id: i64,
    pub volume_id: i64,
    pub volume_label: String,
    pub online: bool,
    pub name: String,
    pub rel_path: String,
    pub display_path: String,
    pub abs_path: Option<String>,
    pub size: i64,
    pub mtime: i64,
    pub ext: String,
    pub file_count: i64,
    pub is_dupe: bool,
    /// Inside a folder that is itself duplicated.
    pub covered: bool,
    /// A folder that behaves like a single file (Logic project, photo library, app…).
    pub is_pkg: bool,
}

/// Volume labels and current mounts, used to turn rows into `Item`s.
pub struct Ctx {
    pub vols: HashMap<i64, VolumeRow>,
    pub mounts: HashMap<i64, PathBuf>,
}

impl Ctx {
    pub fn new(db: &Db) -> Result<Ctx> {
        let mounts = db.online_mounts()?;
        let vols = db.volumes()?.into_iter().map(|v| (v.id, v)).collect();
        Ok(Ctx { vols, mounts })
    }

    #[allow(clippy::too_many_arguments)]
    pub fn item(
        &self,
        kind: &'static str,
        id: i64,
        volume_id: i64,
        name: String,
        rel_path: String,
        size: i64,
        mtime: i64,
        ext: String,
        file_count: i64,
        is_dupe: bool,
        covered: bool,
        is_pkg: bool,
    ) -> Item {
        let label = self.vols.get(&volume_id).map(|v| v.label.clone()).unwrap_or_default();
        let mount = self.mounts.get(&volume_id);
        let abs = mount.map(|m| abs_path(m, &rel_path));
        let display_path = match mount {
            Some(m) => abs_path(&display_root(m), &rel_path).to_string_lossy().into_owned(),
            None => format!("{label}:/{rel_path}"),
        };
        Item {
            kind,
            id,
            volume_id,
            volume_label: label,
            online: mount.is_some(),
            name,
            rel_path,
            display_path,
            abs_path: abs.map(|p| p.to_string_lossy().into_owned()),
            size,
            mtime,
            ext,
            file_count,
            is_dupe,
            covered,
            is_pkg,
        }
    }

    pub fn online_ids(&self) -> Vec<i64> {
        self.mounts.keys().copied().collect()
    }
}

pub const FILE_COLS: &str = "f.id, f.volume_id, f.name, d.path, f.size, f.mtime, f.ext, \
    (f.full_hash IS NOT NULL AND EXISTS(SELECT 1 FROM dupe_groups g WHERE g.kind='file' AND g.hash=f.full_hash)), d.in_dup";
pub const DIR_COLS: &str = "d.id, d.volume_id, d.name, d.path, d.total_size, d.mtime, d.file_count, \
    (d.content_hash IS NOT NULL AND EXISTS(SELECT 1 FROM dupe_groups g WHERE g.kind='dir' AND g.hash=d.content_hash)), \
    COALESCE((SELECT p.in_dup FROM dirs p WHERE p.id=d.parent_id),0), d.is_pkg, d.ext";

pub fn file_item(ctx: &Ctx, r: &rusqlite::Row) -> rusqlite::Result<Item> {
    let dpath: String = r.get(3)?;
    let name: String = r.get(2)?;
    Ok(ctx.item(
        "file",
        r.get(0)?,
        r.get(1)?,
        name.clone(),
        join_rel(&dpath, &name),
        r.get(4)?,
        r.get(5)?,
        r.get(6)?,
        1,
        r.get(7)?,
        r.get::<_, i64>(8)? != 0,
        false,
    ))
}

pub fn dir_item(ctx: &Ctx, r: &rusqlite::Row) -> rusqlite::Result<Item> {
    Ok(ctx.item(
        "dir",
        r.get(0)?,
        r.get(1)?,
        r.get(2)?,
        r.get(3)?,
        r.get(4)?,
        r.get(5)?,
        r.get(10)?,
        r.get(6)?,
        r.get(7)?,
        r.get::<_, i64>(8)? != 0,
        r.get::<_, i64>(9)? != 0,
    ))
}

#[derive(Deserialize, Debug, Clone)]
#[serde(default)]
pub struct SearchQuery {
    pub q: String,
    pub volume_ids: Vec<i64>,
    /// Some(true) = connected drives only, Some(false) = disconnected only.
    pub online: Option<bool>,
    pub category: Option<String>,
    pub min_size: Option<i64>,
    pub max_size: Option<i64>,
    pub modified_after: Option<i64>,
    pub modified_before: Option<i64>,
    pub only_dupes: bool,
    pub include_dirs: bool,
    pub include_files: bool,
    pub sort: String,
    pub limit: i64,
    pub offset: i64,
}

impl Default for SearchQuery {
    fn default() -> Self {
        SearchQuery {
            q: String::new(),
            volume_ids: vec![],
            online: None,
            category: None,
            min_size: None,
            max_size: None,
            modified_after: None,
            modified_before: None,
            only_dupes: false,
            include_dirs: true,
            include_files: true,
            sort: "relevance".into(),
            limit: 200,
            offset: 0,
        }
    }
}

#[derive(Serialize, Debug, Default)]
pub struct SearchResult {
    pub dirs: Vec<Item>,
    pub files: Vec<Item>,
    pub elapsed_ms: u64,
}

fn like_escape(s: &str) -> String {
    let mut o = String::new();
    for c in s.chars() {
        if matches!(c, '%' | '_' | '\\') {
            o.push('\\');
        }
        o.push(c);
    }
    format!("%{o}%")
}

pub fn search(db: &Db, q: &SearchQuery) -> Result<SearchResult> {
    let t0 = std::time::Instant::now();
    let ctx = Ctx::new(db)?;
    let mut out = SearchResult::default();
    let all_tokens: Vec<&str> = q.q.split_whitespace().collect();
    // Tokens with a "/" match folder paths ("Photos/2019", "Backups/Logic").
    let path_tokens: Vec<&str> = all_tokens
        .iter()
        .map(|t| t.trim_matches('/'))
        .filter(|t| !t.is_empty())
        .zip(all_tokens.iter())
        .filter(|(_, orig)| orig.contains('/'))
        .map(|(t, _)| t)
        .collect();
    let tokens: Vec<&str> = all_tokens.iter().copied().filter(|t| !t.contains('/')).collect();
    let fts_terms: Vec<String> = tokens
        .iter()
        .filter(|t| t.chars().count() >= 3)
        .map(|t| format!("\"{}\"", t.replace('"', "\"\"")))
        .collect();
    let short: Vec<&str> = tokens.iter().copied().filter(|t| t.chars().count() < 3).collect();
    let fts = fts_terms.join(" AND ");

    for kind in ["dir", "file"] {
        if (kind == "dir" && !q.include_dirs) || (kind == "file" && !q.include_files) {
            continue;
        }

        let (alias, cols) = if kind == "file" { ("f", FILE_COLS) } else { ("d", DIR_COLS) };
        let mut wh: Vec<String> = Vec::new();
        let mut args: Vec<Value> = Vec::new();
        if !fts.is_empty() {
            args.push(Value::Text(fts.clone()));
            if kind == "file" {
                wh.push("f.id IN (SELECT rowid FROM names_fts WHERE names_fts MATCH ? AND rowid>0 LIMIT 50000)".into());
            } else {
                wh.push("d.id IN (SELECT -rowid FROM names_fts WHERE names_fts MATCH ? AND rowid<0 LIMIT 50000)".into());
            }
        }
        for s in &short {
            wh.push(format!("{alias}.name LIKE ? ESCAPE '\\'"));
            args.push(Value::Text(like_escape(s)));
        }
        for p in &path_tokens {
            if kind == "file" {
                wh.push("(d.path || '/' || f.name) LIKE ? ESCAPE '\\'".into());
            } else {
                wh.push("d.path LIKE ? ESCAPE '\\'".into());
            }
            args.push(Value::Text(like_escape(p)));
        }
        if !q.volume_ids.is_empty() {
            let ids: Vec<String> = q.volume_ids.iter().map(|i| i.to_string()).collect();
            wh.push(format!("{alias}.volume_id IN ({})", ids.join(",")));
        }
        if let Some(on) = q.online {
            let ids: Vec<String> = ctx.online_ids().iter().map(|i| i.to_string()).collect();
            let list = if ids.is_empty() { "-1".to_string() } else { ids.join(",") };
            wh.push(format!("{alias}.volume_id {} IN ({list})", if on { "" } else { "NOT" }));
        }
        let size_col = if kind == "file" { "f.size" } else { "d.total_size" };
        if let Some(m) = q.min_size {
            wh.push(format!("{size_col} >= {m}"));
        }
        if let Some(m) = q.max_size {
            wh.push(format!("{size_col} <= {m}"));
        }
        if let Some(t) = q.modified_after {
            wh.push(format!("{alias}.mtime >= {t}"));
        }
        if let Some(t) = q.modified_before {
            wh.push(format!("{alias}.mtime <= {t}"));
        }
        // Contents of packages (Logic projects, photo libraries…) are noise in results.
        wh.push(format!("{alias}.pkg_id IS NULL"));
        if kind == "file" {
            if let Some(c) = &q.category {
                wh.push(category_sql(c, "f.ext"));
            }
            if q.only_dupes {
                wh.push("f.full_hash IN (SELECT hash FROM dupe_groups WHERE kind='file')".into());
            }
        } else {
            if q.only_dupes {
                wh.push("d.content_hash IN (SELECT hash FROM dupe_groups WHERE kind='dir')".into());
            }
            if let Some(c) = &q.category {
                wh.push(format!("d.is_pkg=1 AND {}", category_sql(c, "d.ext")));
            }
            wh.push("d.depth > 0".into());
        }

        let order = match q.sort.as_str() {
            "size" => format!("{size_col} DESC"),
            "newest" => format!("{alias}.mtime DESC"),
            "oldest" => format!("{alias}.mtime ASC"),
            "name" => format!("{alias}.name"),
            _ => format!("length({alias}.name), {alias}.name"),
        };
        let from = if kind == "file" { "files f JOIN dirs d ON d.id=f.dir_id" } else { "dirs d" };
        let wh = wh.join(" AND ");
        let limit = if kind == "dir" { (q.limit / 4).max(10) } else { q.limit };
        let sql = format!(
            "SELECT {cols} FROM {from} WHERE {wh} ORDER BY {order} LIMIT {limit} OFFSET {}",
            q.offset
        );
        let mut st = db.conn.prepare(&sql)?;
        let rows = st.query_map(rusqlite::params_from_iter(args.iter()), |r| {
            if kind == "file" {
                file_item(&ctx, r)
            } else {
                dir_item(&ctx, r)
            }
        })?;
        let v = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        if kind == "file" {
            out.files = v;
        } else {
            out.dirs = v;
        }
    }
    out.elapsed_ms = t0.elapsed().as_millis() as u64;
    Ok(out)
}

#[derive(Serialize, Debug)]
pub struct Crumb {
    pub id: i64,
    pub name: String,
}

#[derive(Serialize, Debug)]
pub struct DirListing {
    pub dir: Item,
    pub crumbs: Vec<Crumb>,
    pub dirs: Vec<Item>,
    pub files: Vec<Item>,
    pub files_total: i64,
}

/// List one folder of the index (a drive's root when `dir_id` is None).
pub fn list_dir(db: &Db, dir_id: Option<i64>, volume_id: Option<i64>, file_limit: i64) -> Result<DirListing> {
    let ctx = Ctx::new(db)?;
    let id: i64 = match (dir_id, volume_id) {
        (Some(d), _) => d,
        (None, Some(v)) => db.conn.query_row(
            "SELECT id FROM dirs WHERE volume_id=?1 AND parent_id IS NULL ORDER BY total_size DESC LIMIT 1",
            [v],
            |r| r.get(0),
        )?,
        _ => anyhow::bail!("dir_id or volume_id required"),
    };
    let dir = db.conn.query_row(
        &format!("SELECT {DIR_COLS} FROM dirs d WHERE d.id=?1"),
        [id],
        |r| dir_item(&ctx, r),
    )?;
    let mut crumbs = Vec::new();
    let mut cur = Some(id);
    while let Some(c) = cur {
        let (name, parent): (String, Option<i64>) =
            db.conn.query_row("SELECT name, parent_id FROM dirs WHERE id=?1", [c], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?;
        crumbs.push(Crumb { id: c, name });
        cur = parent;
    }
    crumbs.reverse();
    let dirs = db
        .conn
        .prepare(&format!(
            "SELECT {DIR_COLS} FROM dirs d WHERE d.parent_id=?1 ORDER BY d.total_size DESC"
        ))?
        .query_map([id], |r| dir_item(&ctx, r))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let files = db
        .conn
        .prepare(&format!(
            "SELECT {FILE_COLS} FROM files f JOIN dirs d ON d.id=f.dir_id WHERE f.dir_id=?1 ORDER BY f.size DESC LIMIT ?2"
        ))?
        .query_map([id, file_limit], |r| file_item(&ctx, r))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let files_total = db.conn.query_row("SELECT COUNT(*) FROM files WHERE dir_id=?1", [id], |r| r.get(0))?;
    Ok(DirListing { dir, crumbs, dirs, files, files_total })
}
