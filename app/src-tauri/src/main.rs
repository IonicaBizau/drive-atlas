// Prevents an extra console window on Windows in release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use atlas_core::actions::{self, ItemRef};
use atlas_core::index::Db;
use atlas_core::scan::{self, ScanRequest};
use atlas_core::search::{self, SearchQuery};
use atlas_core::settings::{self, Settings};
use atlas_core::stats::{self, FileListQuery, GroupQuery};
use atlas_core::{dupes, volumes, Progress};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager, State};

struct AppState {
    db_path: PathBuf,
    settings_path: PathBuf,
    settings: Mutex<Settings>,
    db: Mutex<Db>,
    job: Mutex<Option<Arc<AtomicBool>>>,
}

type Res<T> = Result<T, String>;

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// Run a read query on a worker thread.
async fn read<T: Send + 'static>(
    app: &AppHandle,
    f: impl FnOnce(&mut Db, &Settings) -> anyhow::Result<T> + Send + 'static,
) -> Res<T> {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let st = app.state::<AppState>();
        let settings = st.settings.lock().unwrap().clone();
        let mut db = st.db.lock().unwrap();
        f(&mut db, &settings).map_err(err)
    })
    .await
    .map_err(err)?
}

#[derive(Serialize)]
struct OnlineStatus {
    id: i64,
    label: String,
    online: bool,
}

/// Cheap check of which indexed drives are connected right now.
#[tauri::command]
async fn online_status(app: AppHandle) -> Res<Vec<OnlineStatus>> {
    read(&app, |db, _| {
        let on = db.online_mounts()?;
        Ok(db
            .volumes()?
            .into_iter()
            .map(|v| OnlineStatus { online: on.contains_key(&v.id), id: v.id, label: v.label })
            .collect())
    })
    .await
}

#[derive(Serialize)]
struct MountedVolume {
    #[serde(flatten)]
    info: volumes::VolumeInfo,
    display_root: String,
    indexed_id: Option<i64>,
}

/// Demo mode (screenshots): hide the real machine's drives and paths.
fn demo() -> bool {
    std::env::var_os("ATLAS_DEMO").is_some()
}

#[tauri::command]
async fn overview(app: AppHandle) -> Res<stats::Overview> {
    let mut o = read(&app, |db, _| stats::overview(db)).await?;
    if demo() {
        for v in &mut o.volumes {
            v.row.mount_point = format!("/Volumes/{}", v.row.label);
            v.display_root = v.row.mount_point.clone();
        }
    }
    Ok(o)
}

#[tauri::command]
async fn summary(app: AppHandle) -> Res<stats::Summary> {
    let mut o = read(&app, |db, _| stats::summary(db)).await?;
    if demo() {
        for v in &mut o.volumes {
            v.row.mount_point = format!("/Volumes/{}", v.row.label);
            v.display_root = v.row.mount_point.clone();
        }
    }
    Ok(o)
}

#[tauri::command]
async fn mounted_volumes(app: AppHandle) -> Res<Vec<MountedVolume>> {
    read(&app, |db, _| {
        if demo() {
            let online = db.online_mounts()?;
            return Ok(db
                .volumes()?
                .into_iter()
                .filter(|v| online.contains_key(&v.id))
                .map(|v| MountedVolume {
                    display_root: format!("/Volumes/{}", v.label),
                    indexed_id: Some(v.id),
                    info: volumes::VolumeInfo {
                        key: v.key,
                        label: v.label.clone(),
                        mount_point: PathBuf::from(&v.mount_point),
                        fs_type: "apfs".into(),
                        total_bytes: if v.label.contains("SSD") { 1_000_000_000_000 } else { 2_000_000_000_000 },
                        free_bytes: if v.label.contains("SSD") { 412_000_000_000 } else { 1_310_000_000_000 },
                        is_ssd: Some(v.label.contains("SSD")),
                        removable: true,
                    },
                })
                .collect());
        }
        let known: std::collections::HashMap<String, i64> =
            db.volumes()?.into_iter().map(|v| (v.key, v.id)).collect();
        Ok(volumes::list_mounted()
            .into_iter()
            .map(|v| MountedVolume {
                display_root: volumes::display_root(&v.mount_point).to_string_lossy().into_owned(),
                indexed_id: known.get(&v.key).copied(),
                info: v,
            })
            .collect())
    })
    .await
}

#[tauri::command]
async fn groups(app: AppHandle, q: GroupQuery) -> Res<Vec<stats::Group>> {
    read(&app, move |db, _| stats::groups(db, &q)).await
}

#[tauri::command]
async fn similar_folders(app: AppHandle, min: f64) -> Res<Vec<stats::SimilarPair>> {
    read(&app, move |db, _| stats::similar_folders(db, min, 100)).await
}

#[tauri::command]
async fn export_dupes(app: AppHandle, q: GroupQuery, path: String) -> Res<usize> {
    read(&app, move |db, _| {
        let mut f = std::io::BufWriter::new(std::fs::File::create(&path)?);
        atlas_core::export::dupes_csv(db, &q, &mut f)
    })
    .await
}

#[tauri::command]
async fn export_search(app: AppHandle, q: SearchQuery, path: String) -> Res<usize> {
    read(&app, move |db, _| {
        let mut f = std::io::BufWriter::new(std::fs::File::create(&path)?);
        atlas_core::export::search_csv(db, &q, &mut f)
    })
    .await
}

#[tauri::command]
async fn folder_diff(app: AppHandle, a: i64, b: i64) -> Res<stats::FolderDiff> {
    read(&app, move |db, _| stats::folder_diff(db, a, b)).await
}

/// Small cached JPEG thumbnail for an image (macOS: `sips`, handles HEIC/RAW).
/// Returns the path to show; elsewhere the original image path is returned.
#[tauri::command]
async fn thumbnail(path: String) -> Res<String> {
    #[cfg(target_os = "macos")]
    {
        static SLOTS: std::sync::Mutex<usize> = std::sync::Mutex::new(0);
        let src = PathBuf::from(&path);
        let md = std::fs::metadata(&src).map_err(err)?;
        let key = blake3::hash(
            format!("{path}|{}|{:?}", md.len(), md.modified().ok()).as_bytes(),
        )
        .to_hex();
        let dir = atlas_core::index::cache_dir().join("thumbs");
        let out = dir.join(format!("{}.jpg", &key[..24]));
        if out.exists() {
            return Ok(out.to_string_lossy().into_owned());
        }
        std::fs::create_dir_all(&dir).map_err(err)?;
        let out2 = out.clone();
        return tauri::async_runtime::spawn_blocking(move || {
            // At most 4 conversions at a time.
            loop {
                let mut n = SLOTS.lock().unwrap();
                if *n < 4 {
                    *n += 1;
                    break;
                }
                drop(n);
                std::thread::sleep(std::time::Duration::from_millis(15));
            }
            let st = std::process::Command::new("sips")
                .args(["-s", "format", "jpeg", "-s", "formatOptions", "70", "-Z", "160"])
                .arg(&src)
                .arg("--out")
                .arg(&out2)
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
            *SLOTS.lock().unwrap() -= 1;
            match st {
                Ok(s) if s.success() && out2.exists() => Ok(out2.to_string_lossy().into_owned()),
                _ => Err("no thumbnail".to_string()),
            }
        })
        .await
        .map_err(err)?;
    }
    #[allow(unreachable_code)]
    Ok(path)
}

#[tauri::command]
async fn history(app: AppHandle, volume_id: Option<i64>) -> Res<Vec<atlas_core::index::HistoryPoint>> {
    read(&app, move |db, _| db.history(volume_id)).await
}

#[tauri::command]
async fn search(app: AppHandle, q: SearchQuery) -> Res<search::SearchResult> {
    read(&app, move |db, _| search::search(db, &q)).await
}

#[tauri::command]
async fn list_dir(app: AppHandle, dir_id: Option<i64>, volume_id: Option<i64>) -> Res<search::DirListing> {
    read(&app, move |db, _| search::list_dir(db, dir_id, volume_id, 1000)).await
}

#[tauri::command]
async fn treemap(app: AppHandle, dir_id: i64) -> Res<Vec<stats::TreeNode>> {
    read(&app, move |db, _| stats::treemap(db, dir_id)).await
}

#[tauri::command]
async fn file_list(app: AppHandle, q: FileListQuery) -> Res<Vec<search::Item>> {
    read(&app, move |db, _| stats::file_list(db, &q)).await
}

#[tauri::command]
async fn categories(app: AppHandle, volume_id: Option<i64>) -> Res<Vec<stats::CategoryStat>> {
    read(&app, move |db, _| stats::categories(db, volume_id)).await
}

#[tauri::command]
async fn trash(app: AppHandle, items: Vec<ItemRef>) -> Res<actions::TrashOutcome> {
    read(&app, move |db, s| actions::trash(db, s, &items)).await
}

#[tauri::command]
async fn reveal(app: AppHandle, item: ItemRef) -> Res<()> {
    read(&app, move |db, _| actions::reveal(&actions::item_path(db, item)?)).await
}

#[tauri::command]
async fn open_item(app: AppHandle, item: ItemRef) -> Res<()> {
    read(&app, move |db, _| actions::open(&actions::item_path(db, item)?)).await
}

#[tauri::command]
async fn forget_volume(app: AppHandle, id: i64) -> Res<()> {
    read(&app, move |db, s| db.forget_volume(id, s.min_dupe_size)).await
}

#[tauri::command]
fn get_settings(state: State<AppState>) -> Settings {
    state.settings.lock().unwrap().clone()
}

#[tauri::command]
fn default_excludes() -> Vec<settings::ExcludeRule> {
    settings::default_excludes()
}

#[tauri::command]
async fn save_settings(app: AppHandle, settings: Settings) -> Res<()> {
    let st = app.state::<AppState>();
    settings.save(&st.settings_path).map_err(err)?;
    let min = settings.min_dupe_size;
    let changed = st.settings.lock().unwrap().min_dupe_size != min;
    *st.settings.lock().unwrap() = settings;
    if changed {
        read(&app, move |db, _| db.refresh_groups(min)).await?;
    }
    Ok(())
}

#[tauri::command]
fn index_info(state: State<AppState>) -> serde_json::Value {
    let size = ["", "-wal", "-shm"]
        .iter()
        .filter_map(|s| std::fs::metadata(format!("{}{s}", state.db_path.display())).ok())
        .map(|m| m.len())
        .sum::<u64>();
    serde_json::json!({ "path": state.db_path, "size": size })
}

/// Optional start-up view/query (used for scripted screenshots and deep links).
#[tauri::command]
fn startup() -> serde_json::Value {
    serde_json::json!({
        "view": std::env::var("ATLAS_START_VIEW").ok(),
        "query": std::env::var("ATLAS_START_QUERY").ok(),
        "theme": std::env::var("ATLAS_THEME").ok(),
        "scan": std::env::var("ATLAS_START_SCAN").ok(),
    })
}

#[tauri::command]
fn job_running(state: State<AppState>) -> bool {
    state.job.lock().unwrap().is_some()
}

#[tauri::command]
fn cancel_job(state: State<AppState>) {
    if let Some(c) = state.job.lock().unwrap().as_ref() {
        c.store(true, Ordering::Relaxed);
    }
}

#[derive(Serialize, Clone)]
struct JobDone {
    kind: String,
    ok: bool,
    error: Option<String>,
    report: Option<serde_json::Value>,
}

fn start_job(
    app: AppHandle,
    kind: &'static str,
    work: impl FnOnce(&AppState, &(dyn Fn(Progress) + Sync), &AtomicBool) -> anyhow::Result<serde_json::Value>
        + Send
        + 'static,
) -> Res<()> {
    let st = app.state::<AppState>();
    let cancel = {
        let mut job = st.job.lock().unwrap();
        if job.is_some() {
            return Err("Another scan is already running".into());
        }
        let c = Arc::new(AtomicBool::new(false));
        *job = Some(c.clone());
        c
    };
    std::thread::spawn(move || {
        let st = app.state::<AppState>();
        let emit_app = app.clone();
        let progress = move |p: Progress| {
            let _ = emit_app.emit("job-progress", &p);
        };
        let r = work(&st, &progress, &cancel);
        *st.job.lock().unwrap() = None;
        let done = match r {
            Ok(v) => JobDone { kind: kind.into(), ok: true, error: None, report: Some(v) },
            Err(e) => JobDone { kind: kind.into(), ok: false, error: Some(format!("{e:#}")), report: None },
        };
        let _ = app.emit("job-done", &done);
    });
    Ok(())
}

#[tauri::command]
fn start_scan(app: AppHandle, roots: Vec<String>, find_dupes: Option<bool>) -> Res<()> {
    start_job(app, "scan", move |st, progress, cancel| {
        let settings = st.settings.lock().unwrap().clone();
        let req = ScanRequest {
            roots: roots.into_iter().map(PathBuf::from).collect(),
            find_dupes,
            volume_override: None,
        };
        Ok(serde_json::to_value(scan::run(&st.db_path, &settings, &req, progress, cancel)?)?)
    })
}

/// Rescan what was indexed before on connected drives (all of them when `volume_ids` is None).
#[tauri::command]
fn start_rescan(app: AppHandle, volume_ids: Option<Vec<i64>>) -> Res<()> {
    start_job(app, "scan", move |st, progress, cancel| {
        let settings = st.settings.lock().unwrap().clone();
        let roots = Db::open(&st.db_path)?.rescan_paths(volume_ids.as_deref())?;
        anyhow::ensure!(!roots.is_empty(), "None of these drives is connected");
        let req = ScanRequest { roots, find_dupes: None, volume_override: None };
        Ok(serde_json::to_value(scan::run(&st.db_path, &settings, &req, progress, cancel)?)?)
    })
}

#[tauri::command]
fn start_dupes(app: AppHandle) -> Res<()> {
    start_job(app, "dupes", move |st, progress, cancel| {
        let settings = st.settings.lock().unwrap().clone();
        let mut db = Db::open(&st.db_path)?;
        Ok(serde_json::to_value(dupes::run(&mut db, &settings, progress, cancel)?)?)
    })
}

fn main() {
    let db_path = std::env::var_os("ATLAS_DB").map(PathBuf::from).unwrap_or_else(Db::default_path);
    let settings_path = Settings::default_path();
    let settings = Settings::load(&settings_path);
    let db = Db::open(&db_path).expect("cannot open index database");

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_window_state::Builder::default().build())
        .manage(AppState {
            db_path,
            settings_path,
            settings: Mutex::new(settings),
            db: Mutex::new(db),
            job: Mutex::new(None),
        })
        .invoke_handler(tauri::generate_handler![
            overview,
            summary,
            mounted_volumes,
            online_status,
            groups,
            similar_folders,
            folder_diff,
            thumbnail,
            history,
            search,
            export_dupes,
            export_search,
            list_dir,
            treemap,
            file_list,
            categories,
            trash,
            reveal,
            open_item,
            forget_volume,
            get_settings,
            default_excludes,
            save_settings,
            index_info,
            job_running,
            startup,
            cancel_job,
            start_scan,
            start_dupes,
            start_rescan,
        ])
        .run(tauri::generate_context!())
        .expect("error while running DriveAtlas");
}
