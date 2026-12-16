//! Volume (drive) discovery and stable identification, so a drive is
//! recognised again even when it is mounted somewhere else.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use sysinfo::{DiskKind, Disks};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct VolumeInfo {
    /// Stable identity: `uuid:…`, `win:…`, `fp:label:size` or `path:…` (folder-based).
    pub key: String,
    pub label: String,
    pub mount_point: PathBuf,
    pub fs_type: String,
    pub total_bytes: u64,
    pub free_bytes: u64,
    pub is_ssd: Option<bool>,
    pub removable: bool,
}

impl VolumeInfo {
    /// A volume identified by a folder path (used for tests and fallbacks).
    pub fn for_folder(path: &Path, label: &str) -> VolumeInfo {
        VolumeInfo {
            key: format!("path:{}", path.display()),
            label: label.into(),
            mount_point: path.to_path_buf(),
            fs_type: String::new(),
            total_bytes: 0,
            free_bytes: 0,
            is_ssd: None,
            removable: false,
        }
    }
}

/// Path shown to users for an item on this volume. The macOS data volume is
/// firmlinked to `/`, so show `/Users/…` rather than `/System/Volumes/Data/Users/…`.
pub fn display_root(mount: &Path) -> PathBuf {
    if cfg!(target_os = "macos") && mount == Path::new("/System/Volumes/Data") {
        PathBuf::from("/")
    } else {
        mount.to_path_buf()
    }
}

static KEY_CACHE: Mutex<Option<HashMap<(PathBuf, u64), String>>> = Mutex::new(None);
static LIST_CACHE: Mutex<Option<(Instant, Vec<VolumeInfo>)>> = Mutex::new(None);

/// Volume UUID via getattrlist(2): a syscall instead of spawning `diskutil`.
#[cfg(target_os = "macos")]
fn getattrlist_uuid(mount: &Path) -> Option<String> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    #[repr(C, packed(4))]
    struct Buf {
        len: u32,
        uuid: [u8; 16],
    }
    let c = CString::new(mount.as_os_str().as_bytes()).ok()?;
    let mut al: libc::attrlist = unsafe { std::mem::zeroed() };
    al.bitmapcount = libc::ATTR_BIT_MAP_COUNT;
    al.volattr = libc::ATTR_VOL_INFO | libc::ATTR_VOL_UUID;
    let mut buf = Buf { len: 0, uuid: [0; 16] };
    let r = unsafe {
        libc::getattrlist(
            c.as_ptr(),
            &mut al as *mut _ as *mut libc::c_void,
            &mut buf as *mut _ as *mut libc::c_void,
            std::mem::size_of::<Buf>(),
            0,
        )
    };
    let u = buf.uuid;
    if r != 0 || u == [0; 16] {
        return None;
    }
    let h = |r: std::ops::Range<usize>| u[r].iter().map(|b| format!("{b:02X}")).collect::<String>();
    Some(format!("uuid:{}-{}-{}-{}-{}", h(0..4), h(4..6), h(6..8), h(8..10), h(10..16)))
}

#[cfg(target_os = "macos")]
fn os_volume_id(mount: &Path) -> Option<String> {
    if let Some(id) = getattrlist_uuid(mount) {
        return Some(id);
    }
    let out = std::process::Command::new("diskutil")
        .arg("info")
        .arg("-plist")
        .arg(mount)
        .output()
        .ok()?;
    let s = String::from_utf8_lossy(&out.stdout);
    let i = s.find("<key>VolumeUUID</key>")?;
    let rest = &s[i..];
    let a = rest.find("<string>")? + "<string>".len();
    let b = rest[a..].find("</string>")?;
    let id = rest[a..a + b].trim();
    (!id.is_empty()).then(|| format!("uuid:{id}"))
}

#[cfg(target_os = "linux")]
fn os_volume_id(mount: &Path) -> Option<String> {
    let info = std::fs::read_to_string("/proc/self/mountinfo").ok()?;
    let mut source = None;
    for line in info.lines() {
        let fields: Vec<&str> = line.split(' ').collect();
        if fields.len() > 4 && Path::new(&fields[4].replace("\\040", " ")) == mount {
            if let Some(sep) = fields.iter().position(|f| *f == "-") {
                source = fields.get(sep + 2).map(|s| s.to_string());
            }
        }
    }
    let dev = std::fs::canonicalize(source?).ok()?;
    for e in std::fs::read_dir("/dev/disk/by-uuid").ok()?.flatten() {
        if std::fs::canonicalize(e.path()).ok().as_deref() == Some(dev.as_path()) {
            return Some(format!("uuid:{}", e.file_name().to_string_lossy()));
        }
    }
    None
}

#[cfg(windows)]
fn os_volume_id(mount: &Path) -> Option<String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::GetVolumeInformationW;
    let mut root: Vec<u16> = mount.as_os_str().encode_wide().collect();
    if root.last() != Some(&(b'\\' as u16)) {
        root.push(b'\\' as u16);
    }
    root.push(0);
    let mut serial: u32 = 0;
    let ok = unsafe {
        GetVolumeInformationW(
            root.as_ptr(),
            std::ptr::null_mut(),
            0,
            &mut serial,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            0,
        )
    };
    (ok != 0).then(|| format!("win:{serial:08X}"))
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
fn os_volume_id(_mount: &Path) -> Option<String> {
    None
}

fn volume_key(mount: &Path, label: &str, total: u64) -> String {
    let ck = (mount.to_path_buf(), total);
    if let Some(k) = KEY_CACHE.lock().unwrap().as_ref().and_then(|m| m.get(&ck)) {
        return k.clone();
    }
    let key = os_volume_id(mount).unwrap_or_else(|| format!("fp:{label}:{total}"));
    KEY_CACHE.lock().unwrap().get_or_insert_with(HashMap::new).insert(ck, key.clone());
    key
}

fn is_hidden_mount(mp: &Path, fs: &str) -> bool {
    let s = mp.to_string_lossy();
    if cfg!(target_os = "macos") {
        // The sealed system volume and its helpers; user data lives on /System/Volumes/Data.
        return s == "/" || (s.starts_with("/System/Volumes/") && s != "/System/Volumes/Data")
            || s.starts_with("/private/var/");
    }
    if cfg!(target_os = "linux") {
        return matches!(fs, "squashfs" | "tmpfs" | "overlay" | "devtmpfs" | "efivarfs")
            || s.starts_with("/boot")
            || s.starts_with("/snap/")
            || s.starts_with("/run/")
            || s.starts_with("/sys")
            || s.starts_with("/proc");
    }
    false
}

fn read_all() -> Vec<VolumeInfo> {
    let disks = Disks::new_with_refreshed_list();
    let root_name = disks
        .list()
        .iter()
        .find(|d| d.mount_point() == Path::new("/"))
        .map(|d| d.name().to_string_lossy().into_owned());
    let mut out: Vec<VolumeInfo> = Vec::new();
    for d in disks.list() {
        let mp = d.mount_point().to_path_buf();
        if out.iter().any(|v| v.mount_point == mp) {
            continue;
        }
        let fs = d.file_system().to_string_lossy().into_owned();
        let mut label = d.name().to_string_lossy().into_owned();
        if cfg!(target_os = "macos") && mp == Path::new("/System/Volumes/Data") {
            label = root_name.clone().unwrap_or_else(|| "Macintosh HD".into());
        }
        if label.is_empty() || label.starts_with("/dev/") {
            label = mp
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| mp.to_string_lossy().into_owned());
        }
        let total = d.total_space();
        out.push(VolumeInfo {
            key: volume_key(&mp, &label, total),
            label,
            mount_point: mp,
            fs_type: fs,
            total_bytes: total,
            free_bytes: d.available_space(),
            is_ssd: match d.kind() {
                DiskKind::SSD => Some(true),
                DiskKind::HDD => Some(false),
                _ => None,
            },
            removable: d.is_removable(),
        });
    }
    out
}

/// All mounted volumes, including system ones (cached for a few seconds).
pub fn list_all() -> Vec<VolumeInfo> {
    let mut cache = LIST_CACHE.lock().unwrap();
    if let Some((t, v)) = cache.as_ref() {
        if t.elapsed() < Duration::from_secs(3) {
            return v.clone();
        }
    }
    let v = read_all();
    *cache = Some((Instant::now(), v.clone()));
    v
}

/// Volumes worth showing to a user (no system/helper mounts).
pub fn list_mounted() -> Vec<VolumeInfo> {
    list_all()
        .into_iter()
        .filter(|v| !is_hidden_mount(&v.mount_point, &v.fs_type))
        .collect()
}

#[cfg(target_os = "macos")]
fn statfs_mount(p: &Path) -> Option<PathBuf> {
    use std::ffi::{CStr, CString};
    use std::os::unix::ffi::{OsStrExt, OsStringExt};
    let c = CString::new(p.as_os_str().as_bytes()).ok()?;
    let mut s: libc::statfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statfs(c.as_ptr(), &mut s) } != 0 {
        return None;
    }
    let m = unsafe { CStr::from_ptr(s.f_mntonname.as_ptr()) };
    Some(PathBuf::from(std::ffi::OsString::from_vec(m.to_bytes().to_vec())))
}

/// Resolve the volume holding `path` and the path relative to its mount point.
pub fn locate(path: &Path) -> anyhow::Result<(VolumeInfo, String)> {
    let p = std::fs::canonicalize(path)?;
    let all = list_all();
    #[cfg(target_os = "macos")]
    let mount = statfs_mount(&p);
    #[cfg(not(target_os = "macos"))]
    let mount: Option<PathBuf> = None;
    let vol = match mount.and_then(|m| all.iter().find(|v| v.mount_point == m).cloned()) {
        Some(v) => v,
        None => all
            .iter()
            .filter(|v| p.starts_with(&v.mount_point))
            .max_by_key(|v| v.mount_point.as_os_str().len())
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("no volume found for {}", p.display()))?,
    };
    Ok((vol.clone(), rel_within(&vol.mount_point, &p)))
}

/// `/`-separated path of `p` relative to `mount`.
pub fn rel_within(mount: &Path, p: &Path) -> String {
    let rel = match p.strip_prefix(mount) {
        Ok(r) => r.to_path_buf(),
        // macOS firmlinks: /Users/x lives on /System/Volumes/Data/Users/x.
        Err(_) => p.strip_prefix("/").map(|r| r.to_path_buf()).unwrap_or_else(|_| p.to_path_buf()),
    };
    rel.components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}
