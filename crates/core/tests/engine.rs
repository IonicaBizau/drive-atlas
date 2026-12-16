use atlas_core::actions::{self, ItemRef, Kind};
use atlas_core::dupes;
use atlas_core::index::Db;
use atlas_core::scan::{self, ScanRequest};
use atlas_core::search::{self, SearchQuery};
use atlas_core::settings::Settings;
use atlas_core::stats::{self, GroupQuery};
use atlas_core::volumes::VolumeInfo;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

fn bytes(seed: u8, n: usize) -> Vec<u8> {
    let mut x: u32 = (seed as u32).wrapping_mul(2654435761).wrapping_add(12345);
    (0..n)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x as u8
        })
        .collect()
}

fn write(p: &Path, data: &[u8]) {
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, data).unwrap();
}

struct Fx {
    _tmp: tempfile::TempDir,
    root: PathBuf,
    db: PathBuf,
    settings: Settings,
}

fn fixture() -> Fx {
    let tmp = tempfile::tempdir().unwrap();
    let root = fs::canonicalize(tmp.path()).unwrap().join("drive");
    fs::create_dir_all(&root).unwrap();
    let db = fs::canonicalize(tmp.path()).unwrap().join("index.db");
    let settings = Settings { min_dupe_size: 1, ..Settings::default() };
    Fx { _tmp: tmp, root, db, settings }
}

fn index(fx: &Fx, label: &str) -> scan::ScanReport {
    let req = ScanRequest {
        roots: vec![fx.root.clone()],
        find_dupes: Some(true),
        volume_override: Some(VolumeInfo::for_folder(&fx.root, label)),
    };
    scan::run(&fx.db, &fx.settings, &req, &|_| {}, &AtomicBool::new(false)).unwrap()
}

#[test]
fn file_duplicates_funnel() {
    let fx = fixture();
    let r = &fx.root;
    let big = bytes(1, 300_000);
    write(&r.join("a/photo.jpg"), &big);
    write(&r.join("b/photo copy.jpg"), &big);
    // Same size, differs only in the middle → partial hash must catch it.
    let mut mid = big.clone();
    mid[150_000] ^= 0xff;
    write(&r.join("c/mid.jpg"), &mid);
    // Same size, same first/last/middle blocks, differs elsewhere → only full hash catches it.
    let mut sneaky = big.clone();
    sneaky[60_000] ^= 0xff;
    write(&r.join("d/sneaky.jpg"), &sneaky);
    // Small identical files.
    write(&r.join("e/note.txt"), b"hello world");
    write(&r.join("f/note2.txt"), b"hello world");
    // Empty files are never reported.
    write(&r.join("g/empty1"), b"");
    write(&r.join("h/empty2"), b"");
    // Hard link is the same file, not a duplicate.
    #[cfg(unix)]
    fs::hard_link(r.join("a/photo.jpg"), r.join("a/photo-hardlink.jpg")).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(r.join("a/photo.jpg"), r.join("a/photo-symlink.jpg")).unwrap();

    let rep = index(&fx, "Test");
    let d = rep.dupes.unwrap();
    assert_eq!(d.file_groups, 2, "{d:?}");
    let db = Db::open(&fx.db).unwrap();
    let gs = stats::groups(&db, &GroupQuery { kind: Some("file".into()), ..Default::default() }).unwrap();
    let big_group = gs.iter().find(|g| g.size == 300_000).unwrap();
    let mut names: Vec<_> = big_group.entries.iter().map(|e| e.name.clone()).collect();
    names.sort();
    // One of the two hard-linked names represents the file; the link itself is not a copy.
    assert_eq!(names.len(), 2);
    assert_eq!(names[0], "photo copy.jpg");
    assert!(names[1] == "photo.jpg" || names[1] == "photo-hardlink.jpg");
    assert_eq!(big_group.wasted, 300_000);
    let small = gs.iter().find(|g| g.size == 11).unwrap();
    assert_eq!(small.copies, 2);
}

#[test]
fn duplicate_folders_topmost_only() {
    let fx = fixture();
    let r = &fx.root;
    for top in ["Photos 2019", "Backup/Photos 2019", "Old/renamed copy"] {
        write(&r.join(top).join("a.txt"), &bytes(2, 5_000));
        write(&r.join(top).join("sub/b.bin"), &bytes(3, 200_000));
        write(&r.join(top).join("sub/deeper/c.bin"), &bytes(4, 70_000));
    }
    // Near copy: one file changed → not a duplicate folder.
    write(&r.join("Changed/a.txt"), &bytes(2, 5_000));
    write(&r.join("Changed/sub/b.bin"), &bytes(9, 200_000));
    write(&r.join("Changed/sub/deeper/c.bin"), &bytes(4, 70_000));

    let rep = index(&fx, "Test");
    let db = Db::open(&fx.db).unwrap();
    let dirs = stats::groups(&db, &GroupQuery { kind: Some("dir".into()), ..Default::default() }).unwrap();
    // "sub/deeper" also exists 4× (3 inside duplicated folders + 1 inside Changed) → reported
    // once, wasting only the uncovered copy.
    let top = dirs.iter().find(|g| g.entries.len() == 3 && g.size == 275_000).expect("top folder group");
    assert_eq!(top.wasted, 275_000 * 2);
    assert!(top.entries.iter().all(|e| !e.covered));
    let deeper = dirs.iter().find(|g| g.size == 70_000).expect("deeper group");
    assert_eq!(deeper.entries.len(), 4);
    assert_eq!(deeper.wasted, 70_000);
    // Inner "sub" folders of the three copies are not reported on their own.
    assert!(!dirs.iter().any(|g| g.size == 270_000));

    // Files fully inside duplicated folders are not listed separately; a.txt and c.bin
    // still have an uncovered copy in Changed/.
    let files = stats::groups(&db, &GroupQuery { kind: Some("file".into()), ..Default::default() }).unwrap();
    assert!(!files.iter().any(|g| g.size == 200_000));
    let a = files.iter().find(|g| g.size == 5_000).unwrap();
    assert_eq!(a.wasted, 5_000);

    let o = stats::overview(&db).unwrap();
    assert_eq!(o.wasted_bytes, rep.dupes.unwrap().wasted_bytes as i64);
    // 2 extra top folders + loose a.txt + the uncovered sub/deeper copy inside Changed/
    assert_eq!(o.wasted_bytes, 275_000 * 2 + 5_000 + 70_000);
    assert_eq!(o.reclaim_now_bytes, o.wasted_bytes);
}

#[test]
fn exclusions_are_configurable() {
    let mut fx = fixture();
    let r = &fx.root;
    write(&r.join("proj/index.js"), b"x");
    write(&r.join("proj/node_modules/lib/index.js"), b"y");
    write(&r.join("proj/.git/HEAD"), b"z");
    write(&r.join("rust/Cargo.toml"), b"");
    write(&r.join("rust/target/debug/app"), b"bin");
    write(&r.join("other/target/keep.txt"), b"keep");
    write(&r.join("custom/skipme/file"), b"q");

    let rep = index(&fx, "T");
    assert_eq!(rep.files, 4, "{rep:?}"); // index.js, Cargo.toml, keep.txt, custom/skipme/file
    assert_eq!(rep.excluded, 3);

    fx.settings.excludes.iter_mut().filter(|r| r.pattern == "node_modules").for_each(|r| r.enabled = false);
    fx.settings.excludes.push(atlas_core::settings::ExcludeRule {
        pattern: "skip*".into(),
        group: "Custom".into(),
        enabled: true,
        when_sibling: None,
    });
    let rep = index(&fx, "T");
    assert_eq!(rep.files, 4); // +node_modules file, −skipme file
    let db = Db::open(&fx.db).unwrap();
    let s = search::search(&db, &SearchQuery { q: "index.js".into(), ..Default::default() }).unwrap();
    assert_eq!(s.files.len(), 2);
}

#[test]
fn search_works_when_drive_is_offline() {
    let fx = fixture();
    write(&fx.root.join("Trips/Vacation 2019/IMG_1234.JPG"), b"photo");
    write(&fx.root.join("Docs/taxes-2019.pdf"), b"pdf");
    index(&fx, "Backup Disk");

    let db = Db::open(&fx.db).unwrap();
    let s = search::search(&db, &SearchQuery { q: "vacation".into(), ..Default::default() }).unwrap();
    assert_eq!(s.dirs.len(), 1);
    assert!(s.dirs[0].online);

    // "Unplug" the drive.
    let moved = fx.root.with_file_name("unplugged");
    fs::rename(&fx.root, &moved).unwrap();
    let s = search::search(&db, &SearchQuery { q: "img_12".into(), ..Default::default() }).unwrap();
    assert_eq!(s.files.len(), 1);
    assert!(!s.files[0].online);
    assert_eq!(s.files[0].display_path, "Backup Disk:/Trips/Vacation 2019/IMG_1234.JPG");
    // Short tokens fall back to LIKE; combined with long ones.
    let s = search::search(&db, &SearchQuery { q: "2019 pd".into(), ..Default::default() }).unwrap();
    assert_eq!(s.files.len(), 1);
    let s = search::search(&db, &SearchQuery { q: "2019".into(), online: Some(false), ..Default::default() }).unwrap();
    assert_eq!(s.dirs.len() + s.files.len(), 2);
    let s = search::search(&db, &SearchQuery { q: "2019".into(), online: Some(true), ..Default::default() }).unwrap();
    assert_eq!(s.dirs.len() + s.files.len(), 0);
    // Path search.
    let s = search::search(&db, &SearchQuery { q: "trips/vacation".into(), ..Default::default() }).unwrap();
    assert_eq!((s.dirs.len(), s.files.len()), (1, 1));
    let s = search::search(&db, &SearchQuery { q: "vacation/ img".into(), ..Default::default() }).unwrap();
    assert_eq!((s.dirs.len(), s.files.len()), (0, 1));
    // Browse works offline too.
    let vol = db.volumes().unwrap()[0].id;
    let l = search::list_dir(&db, None, Some(vol), 100).unwrap();
    assert_eq!(l.dirs.len(), 2);
    assert_eq!(l.dir.size, 8);
}

#[test]
fn rescan_only_rehashes_changed_files() {
    let fx = fixture();
    for i in 0..10 {
        write(&fx.root.join(format!("a/{i}.bin")), &bytes(i, 100_000));
        write(&fx.root.join(format!("b/{i}.bin")), &bytes(i, 100_000));
    }
    let d = index(&fx, "T").dupes.unwrap();
    assert_eq!(d.hashed_files, 40); // 20 partial + 20 full
    let d = index(&fx, "T").dupes.unwrap();
    assert_eq!(d.hashed_files, 0);
    // Rescans within the hour replace the history point instead of adding one.
    let db = Db::open(&fx.db).unwrap();
    let h = db.history(None).unwrap();
    assert_eq!(h.len(), 1);
    assert_eq!(h[0].files, 20);
    drop(db);
    std::thread::sleep(std::time::Duration::from_millis(1100));
    write(&fx.root.join("b/3.bin"), &bytes(77, 100_000));
    let d = index(&fx, "T").dupes.unwrap();
    // b/3.bin gets a new partial; it no longer collides with a/3.bin so no full hash.
    assert_eq!(d.hashed_files, 1);
    let db = Db::open(&fx.db).unwrap();
    assert_eq!(stats::groups(&db, &GroupQuery::default()).unwrap().iter().filter(|g| g.kind == "file").count(), 9);
}

#[test]
fn trash_keeps_last_copy() {
    let fx = fixture();
    write(&fx.root.join("x/one.dat"), &bytes(5, 80_000));
    write(&fx.root.join("y/two.dat"), &bytes(5, 80_000));
    write(&fx.root.join("y/other.dat"), &bytes(6, 10));
    index(&fx, "T");
    let mut db = Db::open(&fx.db).unwrap();
    let g = &stats::groups(&db, &GroupQuery::default()).unwrap()[0];
    let ids: Vec<ItemRef> = g.entries.iter().map(|e| ItemRef { kind: Kind::File, id: e.id }).collect();
    let out = actions::trash(&mut db, &fx.settings, &ids).unwrap();
    assert_eq!(out.trashed.len(), 0, "both copies selected → refuse");
    assert_eq!(out.failed.len(), 2);

    let out = actions::trash(&mut db, &fx.settings, &ids[..1]).unwrap();
    assert_eq!(out.trashed.len(), 1, "{:?}", out.failed);
    assert_eq!(out.freed_bytes, 80_000);
    assert!(stats::groups(&db, &GroupQuery::default()).unwrap().is_empty());
    let l = search::list_dir(&db, None, Some(db.volumes().unwrap()[0].id), 10).unwrap();
    assert_eq!(l.dir.size, 80_010);
    let _ = dupes::run;
}

#[test]
fn tiny_files_still_count_inside_duplicate_folders() {
    let mut fx = fixture();
    fx.settings.min_dupe_size = 4096;
    for top in ["A", "B"] {
        write(&fx.root.join(top).join("tiny.txt"), b"abc");
        write(&fx.root.join(top).join("big.bin"), &bytes(8, 10_000));
    }
    // Loose tiny duplicates outside folders are ignored below the threshold.
    write(&fx.root.join("C/x.txt"), b"same");
    write(&fx.root.join("D/y.txt"), b"same");
    let d = index(&fx, "T").dupes.unwrap();
    assert_eq!(d.dir_groups, 1, "{d:?}");
    assert_eq!(d.file_groups, 0, "{d:?}");
}

#[test]
fn similar_folders_are_found() {
    let fx = fixture();
    for i in 0..6 {
        write(&fx.root.join(format!("Original/p{i}.raw")), &bytes(20 + i, 50_000));
        if i < 5 {
            write(&fx.root.join(format!("Old Backup/p{i}.raw")), &bytes(20 + i, 50_000));
        }
    }
    write(&fx.root.join("Old Backup/notes.txt"), &bytes(99, 9_000));
    index(&fx, "T");
    let db = Db::open(&fx.db).unwrap();
    let s = stats::similar_folders(&db, 0.5, 10).unwrap();
    assert_eq!(s.len(), 1, "{s:?}");
    let p = &s[0];
    assert_eq!(p.shared_files, 5);
    assert!((p.similarity - 250_000.0 / 300_000.0).abs() < 1e-9);
    assert_eq!(p.a_only_files + p.b_only_files, 2);
    let (orig, backup) = if p.a.name == "Original" { (&p.a, &p.b) } else { (&p.b, &p.a) };
    let d = stats::folder_diff(&db, orig.id, backup.id).unwrap();
    assert_eq!(d.same, 5);
    assert_eq!(d.only_a.iter().map(|i| i.name.as_str()).collect::<Vec<_>>(), vec!["p5.raw"]);
    assert_eq!(d.only_b.iter().map(|i| i.name.as_str()).collect::<Vec<_>>(), vec!["notes.txt"]);
    assert!(d.changed.is_empty());
}

#[test]
fn edited_file_invalidates_folder_duplicate_without_recheck() {
    let mut fx = fixture();
    for top in ["A", "B"] {
        write(&fx.root.join(top).join("x.bin"), &bytes(40, 30_000));
        write(&fx.root.join(top).join("sub/y.bin"), &bytes(41, 30_000));
    }
    let d = index(&fx, "T").dupes.unwrap();
    assert_eq!(d.dir_groups, 1);
    // Same size, different content, no duplicate check afterwards.
    std::thread::sleep(std::time::Duration::from_millis(1100));
    write(&fx.root.join("B/sub/y.bin"), &bytes(42, 30_000));
    fx.settings.find_dupes_after_scan = false;
    let req = ScanRequest {
        roots: vec![fx.root.clone()],
        find_dupes: Some(false),
        volume_override: Some(VolumeInfo::for_folder(&fx.root, "T")),
    };
    scan::run(&fx.db, &fx.settings, &req, &|_| {}, &AtomicBool::new(false)).unwrap();
    let db = Db::open(&fx.db).unwrap();
    let g = stats::groups(&db, &GroupQuery { kind: Some("dir".into()), ..Default::default() }).unwrap();
    assert!(g.is_empty(), "stale folder duplicate: {g:?}");
}

#[test]
fn rescan_uses_indexed_roots_only() {
    let fx = fixture();
    write(&fx.root.join("Pictures/a.jpg"), b"a");
    write(&fx.root.join("Pictures/2020/b.jpg"), b"b");
    write(&fx.root.join("Music/c.mp3"), b"c");
    write(&fx.root.join("Other/d.txt"), b"d");
    let vol = VolumeInfo::for_folder(&fx.root, "T");
    let run = |roots: Vec<PathBuf>| {
        let req = ScanRequest { roots, find_dupes: Some(false), volume_override: Some(vol.clone()) };
        scan::run(&fx.db, &fx.settings, &req, &|_| {}, &AtomicBool::new(false)).unwrap()
    };
    run(vec![fx.root.join("Pictures/2020")]);
    run(vec![fx.root.join("Music")]);
    run(vec![fx.root.join("Pictures")]); // folds Pictures/2020 into Pictures
    let db = Db::open(&fx.db).unwrap();
    let id = db.volumes().unwrap()[0].id;
    assert_eq!(db.roots(id).unwrap(), vec!["Music".to_string(), "Pictures".to_string()]);
    let paths = db.rescan_paths(None).unwrap();
    assert_eq!(paths, vec![fx.root.join("Music"), fx.root.join("Pictures")]);
    let r = run(paths);
    assert_eq!(r.files, 3); // Other/ is never walked
}

#[test]
fn packages_behave_like_single_files() {
    let fx = fixture();
    // Two copies of a Logic project plus a different project sharing one audio file.
    for top in ["Music/Song.logicx", "Backup/Song.logicx"] {
        write(&fx.root.join(top).join("Alternatives/000/ProjectData"), &bytes(60, 40_000));
        write(&fx.root.join(top).join("Resources/Audio/vocals.wav"), &bytes(61, 300_000));
    }
    write(&fx.root.join("Music/Other.logicx/Alternatives/000/ProjectData"), &bytes(62, 40_000));
    write(&fx.root.join("Music/Other.logicx/Resources/Audio/vocals.wav"), &bytes(61, 300_000));
    let d = index(&fx, "T").dupes.unwrap();
    let db = Db::open(&fx.db).unwrap();
    let dirs = stats::groups(&db, &GroupQuery { kind: Some("dir".into()), ..Default::default() }).unwrap();
    // The whole project is the duplicate…
    assert_eq!(dirs.len(), 1, "{dirs:?}");
    assert_eq!(dirs[0].name, "Song.logicx");
    assert!(dirs[0].entries.iter().all(|e| e.is_pkg && e.ext == "logicx"));
    // …and files inside packages are never offered on their own (shared vocals.wav).
    assert_eq!(d.file_groups, 0, "{d:?}");
    // Packages count as Audio in the space breakdown, as 3 items.
    let cats = stats::categories(&db, None).unwrap();
    let audio = cats.iter().find(|c| c.name == "Audio").unwrap();
    assert_eq!(audio.files, 3);
    assert_eq!(audio.bytes, 3 * 340_000);
    // Search finds the package, not its innards.
    let s = search::search(&db, &SearchQuery { q: "vocals".into(), ..Default::default() }).unwrap();
    assert!(s.files.is_empty());
    let s = search::search(&db, &SearchQuery { q: "song".into(), ..Default::default() }).unwrap();
    assert_eq!(s.dirs.len(), 2);
    // Inner files can't be trashed individually.
    let inner: i64 = db.conn.query_row("SELECT id FROM files WHERE name='vocals.wav' LIMIT 1", [], |r| r.get(0)).unwrap();
    drop(db);
    let mut db = Db::open(&fx.db).unwrap();
    let out = actions::trash(&mut db, &fx.settings, &[ItemRef { kind: Kind::File, id: inner }]).unwrap();
    assert_eq!(out.trashed.len(), 0);
    assert!(out.failed[0].1.contains("package"));
}

#[test]
fn rescans_keep_folder_volumes() {
    let fx = fixture();
    write(&fx.root.join("a/x.txt"), b"x");
    index(&fx, "My Folder Drive");
    // A plain rescan (no override), as the app does when a drive is reconnected.
    let db = Db::open(&fx.db).unwrap();
    let roots = db.rescan_paths(None).unwrap();
    drop(db);
    let req = ScanRequest { roots, find_dupes: Some(false), volume_override: None };
    scan::run(&fx.db, &fx.settings, &req, &|_| {}, &AtomicBool::new(false)).unwrap();
    let db = Db::open(&fx.db).unwrap();
    let vols = db.volumes().unwrap();
    assert_eq!(vols.len(), 1, "{vols:?}");
    assert_eq!(vols[0].label, "My Folder Drive");
}

#[test]
fn backups_vs_same_drive_waste() {
    let fx = fixture();
    // Same drive: two copies of one file. Across drives would need two volumes, so use
    // two folder volumes indexed into the same database.
    write(&fx.root.join("laptop/a/movie.mp4"), &bytes(70, 90_000));
    write(&fx.root.join("laptop/b/movie copy.mp4"), &bytes(70, 90_000));
    write(&fx.root.join("laptop/c/report.pdf"), &bytes(71, 50_000));
    write(&fx.root.join("backup/c/report.pdf"), &bytes(71, 50_000));
    for (dir, label) in [("laptop", "Laptop"), ("backup", "Backup")] {
        let root = fx.root.join(dir);
        let req = ScanRequest {
            roots: vec![root.clone()],
            find_dupes: Some(true),
            volume_override: Some(VolumeInfo::for_folder(&root, label)),
        };
        scan::run(&fx.db, &fx.settings, &req, &|_| {}, &AtomicBool::new(false)).unwrap();
    }
    let db = Db::open(&fx.db).unwrap();
    let same = stats::groups(&db, &GroupQuery { scope: Some("same".into()), kind: Some("file".into()), ..Default::default() }).unwrap();
    // report.pdf sits in identical folders c/ on both drives: reported as that folder.
    let across = stats::groups(&db, &GroupQuery { scope: Some("across".into()), ..Default::default() }).unwrap();
    assert_eq!(same.len(), 1);
    assert_eq!(same[0].size, 90_000);
    assert_eq!(across.len(), 1);
    assert_eq!((across[0].kind.as_str(), across[0].size), ("dir", 50_000));
    let o = stats::overview(&db).unwrap();
    assert_eq!(o.same_drive_bytes, 90_000);
}

#[cfg(unix)]
#[test]
fn unreadable_folders_keep_their_index() {
    use std::os::unix::fs::PermissionsExt;
    let fx = fixture();
    write(&fx.root.join("ok/a.txt"), b"aaaa");
    write(&fx.root.join("locked/deep/b.txt"), b"bbbbbbbb");
    write(&fx.root.join("locked/c.txt"), b"cc");
    index(&fx, "T");
    // The folder becomes unreadable (permissions, flaky cable…) and a new file appears elsewhere.
    fs::set_permissions(fx.root.join("locked"), fs::Permissions::from_mode(0o000)).unwrap();
    write(&fx.root.join("ok/new.txt"), b"n");
    let r = index(&fx, "T");
    fs::set_permissions(fx.root.join("locked"), fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(r.changes.dirs_kept, 1, "{r:?}");
    assert_eq!(r.changes.files_removed, 0);
    assert_eq!(r.changes.files_added, 1);
    let db = Db::open(&fx.db).unwrap();
    let s = search::search(&db, &SearchQuery { q: "b.txt".into(), ..Default::default() }).unwrap();
    assert_eq!(s.files.len(), 1, "file inside the unreadable folder is still indexed");
    let root = search::list_dir(&db, None, Some(db.volumes().unwrap()[0].id), 10).unwrap();
    assert_eq!(root.dir.size, 4 + 8 + 2 + 1, "totals still include the kept folder");
}
