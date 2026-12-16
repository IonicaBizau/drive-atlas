use anyhow::Result;
use atlas_core::{
    dupes,
    index::Db,
    scan::{self, ScanRequest},
    search::{self, SearchQuery},
    settings::Settings,
    stats::{self, GroupQuery},
    volumes, Progress,
};
use clap::{Parser, Subcommand};
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

#[derive(Parser)]
#[command(name = "atlas", version, about = "DriveAtlas — index your drives, search them offline, find duplicates")]
struct Cli {
    /// Index database (default: the app's data folder)
    #[arg(long, global = true, env = "ATLAS_DB")]
    db: Option<PathBuf>,
    /// Settings file (default: the app's config)
    #[arg(long, global = true)]
    settings: Option<PathBuf>,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Index folders or whole drives (metadata only, very fast)
    Index {
        roots: Vec<PathBuf>,
        /// Extra folder names/globs to skip
        #[arg(long)]
        exclude: Vec<String>,
        /// Don't apply the default exclusions (node_modules, .git, …)
        #[arg(long)]
        no_default_excludes: bool,
        /// Also find duplicates afterwards
        #[arg(long)]
        dupes: bool,
        /// Store everything as one pseudo-volume with this label (folder mode)
        #[arg(long)]
        as_volume: Option<String>,
    },
    /// Re-index everything indexed before on connected drives
    Rescan {
        /// Also find duplicates afterwards
        #[arg(long)]
        dupes: bool,
    },
    /// Find duplicate files and folders in the index
    Dupes {
        /// Only list folders
        #[arg(long)]
        folders: bool,
        /// Only list files
        #[arg(long)]
        files: bool,
        #[arg(long, default_value_t = 20)]
        limit: i64,
        /// Don't hash, just list what's known
        #[arg(long)]
        no_hash: bool,
        #[arg(long)]
        json: bool,
        /// Write every duplicate set as CSV to stdout
        #[arg(long)]
        csv: bool,
        /// Only copies on the same drive ("same") or spread across drives ("across")
        #[arg(long)]
        scope: Option<String>,
    },
    /// Search file and folder names across all indexed drives
    Search {
        query: Vec<String>,
        #[arg(long)]
        offline: bool,
        #[arg(long, default_value_t = 50)]
        limit: i64,
        #[arg(long)]
        json: bool,
        /// Write results as CSV to stdout
        #[arg(long)]
        csv: bool,
    },
    /// List known drives
    Volumes {
        /// Show mounted drives instead of indexed ones
        #[arg(long)]
        mounted: bool,
    },
    /// Space usage overview
    Stats {
        #[arg(long)]
        json: bool,
    },
}

fn human(b: i64) -> String {
    let units = ["B", "KB", "MB", "GB", "TB", "PB"];
    let mut v = b as f64;
    let mut i = 0;
    while v >= 1000.0 && i < units.len() - 1 {
        v /= 1000.0;
        i += 1;
    }
    if i == 0 {
        format!("{b} B")
    } else {
        format!("{v:.1} {}", units[i])
    }
}

fn printer(p: Progress) {
    let line = match p {
        Progress::Walk { files, dirs, bytes, elapsed_ms, .. } => format!(
            "indexing: {files} files, {dirs} folders, {} — {:.0} files/s",
            human(bytes as i64),
            files as f64 / (elapsed_ms.max(1) as f64 / 1000.0)
        ),
        Progress::Writing { volume, files } => format!("saving {files} entries for {volume}"),
        Progress::Hash { phase, files_done, files_total, bytes_done, bytes_total, .. } => format!(
            "{phase}: {files_done}/{files_total} files, {} / {}",
            human(bytes_done as i64),
            human(bytes_total as i64)
        ),
        Progress::Folders => "comparing folders".into(),
    };
    eprint!("\r\x1b[2K{line}");
    let _ = std::io::stderr().flush();
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let db_path = cli.db.clone().unwrap_or_else(Db::default_path);
    let settings_path = cli.settings.clone().unwrap_or_else(Settings::default_path);
    let mut settings = Settings::load(&settings_path);
    let cancel = AtomicBool::new(false);

    match cli.cmd {
        Cmd::Index { roots, exclude, no_default_excludes, dupes, as_volume } => {
            if no_default_excludes {
                settings.excludes.iter_mut().for_each(|r| r.enabled = false);
            }
            for e in exclude {
                settings.excludes.push(atlas_core::settings::ExcludeRule {
                    pattern: e,
                    group: "CLI".into(),
                    enabled: true,
                    when_sibling: None,
                });
            }
            let volume_override = as_volume.map(|label| {
                let root = std::fs::canonicalize(&roots[0]).expect("root");
                volumes::VolumeInfo::for_folder(&root, &label)
            });
            let req = ScanRequest { roots, find_dupes: Some(dupes), volume_override };
            let r = scan::run(&db_path, &settings, &req, &printer, &cancel)?;
            eprintln!();
            println!(
                "Indexed {} files in {} folders ({}) in {:.2}s — walk {:.2}s, {:.0} files/s{}",
                r.files,
                r.dirs,
                human(r.bytes as i64),
                r.total_ms as f64 / 1000.0,
                r.walk_ms as f64 / 1000.0,
                r.files as f64 / (r.walk_ms.max(1) as f64 / 1000.0),
                if r.errors > 0 { format!(", {} unreadable", r.errors) } else { String::new() }
            );
            let c = &r.changes;
            println!(
                "Changes: +{} ~{} -{} files, +{} ~{} -{} folders",
                c.files_added, c.files_changed, c.files_removed, c.dirs_added, c.dirs_changed, c.dirs_removed
            );
            if r.excluded > 0 {
                println!("Skipped {} excluded folders", r.excluded);
            }
            if c.dirs_kept > 0 {
                println!("Kept {} unreadable folders as previously indexed", c.dirs_kept);
            }
            if let Some(d) = r.dupes {
                println!(
                    "Duplicates: {} file groups, {} folder groups, {} reclaimable (hashed {} files / {} in {:.2}s)",
                    d.file_groups,
                    d.dir_groups,
                    human(d.wasted_bytes as i64),
                    d.hashed_files,
                    human(d.hashed_bytes as i64),
                    d.elapsed_ms as f64 / 1000.0
                );
            }
        }
        Cmd::Rescan { dupes } => {
            let roots = Db::open(&db_path)?.rescan_paths(None)?;
            anyhow::ensure!(!roots.is_empty(), "no indexed drive is connected");
            let req = ScanRequest { roots, find_dupes: Some(dupes), volume_override: None };
            let r = scan::run(&db_path, &settings, &req, &printer, &cancel)?;
            eprintln!();
            let c = &r.changes;
            println!(
                "Rescanned {} files in {:.2}s: +{} ~{} -{} files",
                r.files,
                r.total_ms as f64 / 1000.0,
                c.files_added,
                c.files_changed,
                c.files_removed
            );
        }
        Cmd::Dupes { folders, files, limit, no_hash, json, csv, scope } => {
            let mut db = Db::open(&db_path)?;
            if !no_hash {
                let r = dupes::run(&mut db, &settings, &printer, &cancel)?;
                eprintln!();
                eprintln!(
                    "hashed {} files ({}) in {:.2}s",
                    r.hashed_files,
                    human(r.hashed_bytes as i64),
                    r.elapsed_ms as f64 / 1000.0
                );
            }
            let kind = if folders { Some("dir".into()) } else if files { Some("file".into()) } else { None };
            if csv {
                let mut out = std::io::stdout().lock();
                atlas_core::export::dupes_csv(&db, &GroupQuery { kind, scope, ..Default::default() }, &mut out)?;
                return Ok(());
            }
            let groups = stats::groups(&db, &GroupQuery { kind, limit, scope, ..Default::default() })?;
            if json {
                println!("{}", serde_json::to_string_pretty(&groups)?);
            } else {
                for g in groups {
                    println!(
                        "\n{} {} — {} × {} ({} reclaimable)",
                        if g.entries.iter().any(|e| e.is_pkg) { "📦" } else if g.kind == "dir" { "📁" } else { "📄" },
                        g.name,
                        g.copies,
                        human(g.size),
                        human(g.wasted)
                    );
                    for e in g.entries {
                        println!(
                            "   {}{}{}",
                            e.display_path,
                            if e.online { "" } else { "  [offline]" },
                            if e.covered { "  (inside duplicate folder)" } else { "" }
                        );
                    }
                }
            }
        }
        Cmd::Search { query, offline, limit, json, csv } => {
            let db = Db::open(&db_path)?;
            let q = SearchQuery {
                q: query.join(" "),
                online: offline.then_some(false),
                limit,
                ..Default::default()
            };
            if csv {
                atlas_core::export::search_csv(&db, &q, &mut std::io::stdout().lock())?;
                return Ok(());
            }
            let r = search::search(&db, &q)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&r)?);
            } else {
                for i in r.dirs.iter().chain(r.files.iter()) {
                    println!(
                        "{} {:>10}  {}{}",
                        if i.kind == "dir" { "📁" } else { "  " },
                        human(i.size),
                        i.display_path,
                        if i.online { "" } else { "  [offline]" }
                    );
                }
                eprintln!("({} folders, {} files in {} ms)", r.dirs.len(), r.files.len(), r.elapsed_ms);
            }
        }
        Cmd::Volumes { mounted } => {
            if mounted {
                for v in volumes::list_mounted() {
                    println!(
                        "{:<24} {:<32} {:>10} free of {:>10}  {}",
                        v.label,
                        v.mount_point.display(),
                        human(v.free_bytes as i64),
                        human(v.total_bytes as i64),
                        v.key
                    );
                }
            } else {
                let db = Db::open(&db_path)?;
                for v in stats::overview(&db)?.volumes {
                    println!(
                        "{:<24} {:>10} indexed  {:>9} files  {}",
                        v.row.label,
                        human(v.indexed_bytes),
                        v.indexed_files,
                        if v.online { format!("online at {}", v.row.mount_point) } else { "offline".into() }
                    );
                }
            }
        }
        Cmd::Stats { json } => {
            let db = Db::open(&db_path)?;
            let o = stats::overview(&db)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&o)?);
            } else {
                println!(
                    "{} files, {} indexed across {} drives",
                    o.total_files,
                    human(o.total_bytes),
                    o.volumes.len()
                );
                println!(
                    "Reclaimable: {} ({} in duplicate folders, {} in duplicate files); {} on connected drives",
                    human(o.wasted_bytes),
                    human(o.wasted_dir_bytes),
                    human(o.wasted_file_bytes),
                    human(o.reclaim_now_bytes)
                );
                for c in o.categories {
                    println!("  {:<26} {:>10}  {:>9} files", c.name, human(c.bytes), c.files);
                }
            }
        }
    }
    Ok(())
}
