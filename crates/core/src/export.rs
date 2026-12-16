//! CSV exports (duplicates, search results) for spreadsheets and scripts.

use crate::index::Db;
use crate::search::{self, Item, SearchQuery};
use crate::stats::{self, GroupQuery};
use anyhow::Result;
use std::io::Write;

fn field(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

fn date(secs: i64) -> String {
    // YYYY-MM-DD from a Unix timestamp (UTC), without pulling in a date crate.
    let days = secs.div_euclid(86_400);
    let (mut y, mut d) = (1970i64, days);
    loop {
        let len = if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 { 366 } else { 365 };
        if d < len {
            break;
        }
        d -= len;
        y += 1;
    }
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let months = [31, if leap { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    let mut m = 0;
    while d >= months[m] {
        d -= months[m];
        m += 1;
    }
    format!("{y:04}-{:02}-{:02}", m + 1, d + 1)
}

fn item_cols(i: &Item) -> String {
    [
        field(&i.volume_label),
        if i.online { "yes".into() } else { "no".into() },
        field(&format!("/{}", i.rel_path)),
        field(i.abs_path.as_deref().unwrap_or("")),
        i.size.to_string(),
        date(i.mtime),
    ]
    .join(",")
}

/// Every duplicate set, one row per copy.
pub fn dupes_csv(db: &Db, q: &GroupQuery, w: &mut impl Write) -> Result<usize> {
    writeln!(w, "set,kind,name,copies,size_bytes,reclaimable_bytes,drive,connected,path,absolute_path,item_bytes,modified,inside_duplicate_folder")?;
    let mut n = 0;
    let mut offset = 0;
    loop {
        let page = stats::groups(db, &GroupQuery { limit: 500, offset, ..q.clone() })?;
        if page.is_empty() {
            break;
        }
        offset += page.len() as i64;
        for g in &page {
            n += 1;
            let kind = if g.entries.iter().any(|e| e.is_pkg) { "package" } else if g.kind == "dir" { "folder" } else { "file" };
            for e in &g.entries {
                writeln!(
                    w,
                    "{n},{kind},{},{},{},{},{},{}",
                    field(&g.name),
                    g.copies,
                    g.size,
                    g.wasted,
                    item_cols(e),
                    if e.covered { "yes" } else { "no" }
                )?;
            }
        }
    }
    Ok(n)
}

/// Search results (folders, packages and files).
pub fn search_csv(db: &Db, q: &SearchQuery, w: &mut impl Write) -> Result<usize> {
    let r = search::search(db, &SearchQuery { limit: q.limit.max(100_000), offset: 0, ..q.clone() })?;
    writeln!(w, "kind,name,drive,connected,path,absolute_path,size_bytes,modified,duplicate")?;
    let mut n = 0;
    for i in r.dirs.iter().chain(r.files.iter()) {
        let kind = if i.is_pkg { "package" } else if i.kind == "dir" { "folder" } else { "file" };
        writeln!(w, "{kind},{},{},{}", field(&i.name), item_cols(i), if i.is_dupe { "yes" } else { "no" })?;
        n += 1;
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    #[test]
    fn dates_and_quoting() {
        assert_eq!(super::date(0), "1970-01-01");
        assert_eq!(super::date(951_782_400), "2000-02-29");
        assert_eq!(super::date(1_766_000_000), "2025-12-17");
        assert_eq!(super::field("a,\"b\""), "\"a,\"\"b\"\"\"");
        assert_eq!(super::field("plain"), "plain");
    }
}
