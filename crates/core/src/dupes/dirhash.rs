//! Duplicate folders. Tier 1: the structure signature computed during the walk
//! (names + sizes, no I/O) rules out almost every folder. Tier 2: for folders
//! whose signature collides, a Merkle content hash over child file hashes.

use crate::index::Db;
use anyhow::Result;
use rusqlite::params;
use std::collections::{HashMap, HashSet};

struct D {
    id: i64,
    parent: Option<i64>,
    name: String,
    sig: Option<Vec<u8>>,
    total: i64,
    depth: i64,
}

pub fn compute(db: &mut Db) -> Result<()> {
    let dirs: Vec<D> = db
        .conn
        .prepare("SELECT id, parent_id, name, struct_sig, total_size, depth FROM dirs")?
        .query_map([], |r| {
            Ok(D {
                id: r.get(0)?,
                parent: r.get(1)?,
                name: r.get(2)?,
                sig: r.get(3)?,
                total: r.get(4)?,
                depth: r.get(5)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;

    let mut sig_count: HashMap<&[u8], u32> = HashMap::new();
    for d in &dirs {
        if d.total > 0 {
            if let Some(s) = &d.sig {
                *sig_count.entry(s.as_slice()).or_default() += 1;
            }
        }
    }
    let mut cand: Vec<usize> = (0..dirs.len())
        .filter(|&i| {
            let d = &dirs[i];
            d.total > 0 && d.sig.as_deref().is_some_and(|s| sig_count[s] > 1)
        })
        .collect();
    let mut children: HashMap<i64, Vec<usize>> = HashMap::new();
    for (i, d) in dirs.iter().enumerate() {
        if let Some(p) = d.parent {
            children.entry(p).or_default().push(i);
        }
    }
    for v in children.values_mut() {
        v.sort_by(|a, b| dirs[*a].name.cmp(&dirs[*b].name));
    }

    // Files of candidate folders.
    type NamedHashes = Vec<(String, Option<Vec<u8>>)>;
    let mut files: HashMap<i64, NamedHashes> = HashMap::new();
    {
        let tx = db.conn.transaction()?;
        tx.execute_batch(
            "CREATE TEMP TABLE IF NOT EXISTS cand_dirs(id INTEGER PRIMARY KEY); DELETE FROM cand_dirs;",
        )?;
        {
            let mut ins = tx.prepare("INSERT INTO cand_dirs(id) VALUES(?1)")?;
            for &i in &cand {
                ins.execute([dirs[i].id])?;
            }
            let mut st = tx.prepare(
                "SELECT dir_id, name, full_hash FROM files WHERE dir_id IN (SELECT id FROM cand_dirs) ORDER BY dir_id, name",
            )?;
            let mut rows = st.query([])?;
            while let Some(r) = rows.next()? {
                files.entry(r.get(0)?).or_default().push((r.get(1)?, r.get(2)?));
            }
        }
        tx.commit()?;
    }

    // Bottom-up content hashes.
    cand.sort_by_key(|&i| std::cmp::Reverse(dirs[i].depth));
    let mut content: HashMap<i64, Option<[u8; 32]>> = HashMap::new();
    for &i in &cand {
        let d = &dirs[i];
        let mut h = blake3::Hasher::new();
        let mut ok = true;
        if let Some(fs) = files.get(&d.id) {
            for (name, hash) in fs {
                match hash {
                    Some(hash) => {
                        h.update(b"f");
                        h.update(name.as_bytes());
                        h.update(&[0]);
                        h.update(hash);
                    }
                    None => {
                        ok = false;
                        break;
                    }
                }
            }
        }
        if ok {
            for &c in children.get(&d.id).map(|v| v.as_slice()).unwrap_or(&[]) {
                let child = &dirs[c];
                h.update(b"d");
                h.update(child.name.as_bytes());
                h.update(&[0]);
                if child.total == 0 {
                    h.update(b"<empty>");
                    continue;
                }
                match content.get(&child.id) {
                    Some(Some(ch)) => {
                        h.update(ch);
                    }
                    _ => {
                        ok = false;
                        break;
                    }
                }
            }
        }
        content.insert(d.id, ok.then(|| *h.finalize().as_bytes()));
    }

    // Folders that have at least one identical twin, and everything inside them.
    let mut counts: HashMap<[u8; 32], u32> = HashMap::new();
    for h in content.values().flatten() {
        *counts.entry(*h).or_default() += 1;
    }
    let mut in_dup: HashSet<i64> = HashSet::new();
    for (&id, h) in &content {
        if let Some(h) = h {
            if counts[h] > 1 && !in_dup.contains(&id) {
                let mut stack = vec![id];
                while let Some(x) = stack.pop() {
                    if in_dup.insert(x) {
                        if let Some(cs) = children.get(&x) {
                            stack.extend(cs.iter().map(|&c| dirs[c].id));
                        }
                    }
                }
            }
        }
    }

    let tx = db.conn.transaction()?;
    tx.execute(
        "UPDATE dirs SET content_hash=NULL, in_dup=0 WHERE content_hash IS NOT NULL OR in_dup<>0",
        [],
    )?;
    {
        let mut up = tx.prepare("UPDATE dirs SET content_hash=?2 WHERE id=?1")?;
        for (id, h) in &content {
            if let Some(h) = h {
                // Only store hashes that matter (shared by ≥2 folders) to keep the index small.
                if counts[h] > 1 {
                    up.execute(params![id, &h[..]])?;
                }
            }
        }
        let mut mark = tx.prepare("UPDATE dirs SET in_dup=1 WHERE id=?1")?;
        for id in &in_dup {
            mark.execute([id])?;
        }
    }
    tx.commit()?;
    Ok(())
}
